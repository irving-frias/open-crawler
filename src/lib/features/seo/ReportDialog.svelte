<script lang="ts">
  import { getSettings } from '#lib/api/settings.ts';
  import { getSeoOverview } from '#lib/api/seo.ts';
  import { exportReportPdf, localizeWorklistIssues, type ReportOptions } from '#lib/api/report.ts';
  import type { SeoOverview } from '#lib/api/types.ts';
  import { m } from '#lib/paraglide/messages.js';
  import { getLocale } from '#lib/paraglide/runtime.js';
  import { openPath } from '@tauri-apps/plugin-opener';
  import { toast } from 'svelte-sonner';
  import * as Dialog from '#lib/components/ui/dialog/index.js';
  import { Button } from '#lib/components/ui/button/index.js';

  let {
    open = $bindable(false),
    projectId,
  }: {
    open: boolean;
    projectId: string;
  } = $props();

  let includeSummary = $state(true);
  let includeWorklist = $state(true);
  let includeTopUrls = $state(true);
  let exporting = $state(false);
  let agencyName = $state('');
  let overview = $state<SeoOverview | null>(null);

  $effect(() => {
    if (open) {
      loadBrand();
      loadOverview();
    }
  });

  async function loadBrand() {
    try {
      const settings = await getSettings();
      agencyName = settings.agency_name ?? '';
    } catch {
      agencyName = '';
    }
  }

  async function loadOverview() {
    try {
      overview = await getSeoOverview(projectId);
    } catch {
      overview = null;
    }
  }

  async function onExport() {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const picked = await save({
      defaultPath: `informe-seo-${projectId}.pdf`,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!picked) return;
    const path = picked.toLowerCase().endsWith('.pdf') ? picked : `${picked}.pdf`;
    exporting = true;
    try {
      const options: ReportOptions = {
        include_summary: includeSummary,
        include_worklist: includeWorklist,
        include_top_urls: includeTopUrls,
        locale: getLocale(),
        localized_issues: overview ? localizeWorklistIssues(overview.top_issues) : [],
      };
      const result = await exportReportPdf(projectId, options, path);
      toast.success(m['report.done']({ path: result.path }), {
        action: {
          label: m['report.open_file'](),
          onClick: () => {
            openPath(result.path).catch((e) => toast.error(String(e)));
          },
        },
      });
      open = false;
    } catch (e) {
      toast.error(String(e));
    } finally {
      exporting = false;
    }
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content class="max-w-md">
    <Dialog.Header>
      <Dialog.Title>{m['report.title']()}</Dialog.Title>
    </Dialog.Header>
    <p class="text-sm text-muted-foreground">{m['report.description']()}</p>
    <div class="flex flex-col gap-3 py-2">
      <label class="report-option flex items-center gap-2 text-sm">
        <input type="checkbox" bind:checked={includeSummary} />
        {m['report.summary']()}
      </label>
      <label class="report-option flex items-center gap-2 text-sm">
        <input type="checkbox" bind:checked={includeWorklist} />
        {m['report.worklist']()}
      </label>
      <label class="report-option flex items-center gap-2 text-sm">
        <input type="checkbox" bind:checked={includeTopUrls} />
        {m['report.top_urls']()}
      </label>
    </div>
    <p class="text-sm text-muted-foreground">
      {agencyName ? m['report.brand_note']({ agency: agencyName }) : m['report.no_brand']()}
    </p>
    <Dialog.Footer>
      <Button variant="outline" onclick={() => (open = false)}>{m['settings.cancel']()}</Button>
      <Button onclick={onExport} disabled={exporting}>
        {exporting ? m['report.exporting']() : m['report.export']()}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>

<style>
  .report-option {
    overflow-wrap: anywhere;
  }

  @media (max-width: 767px) {
    .report-option {
      min-height: 44px;
    }

    :global([data-slot='dialog-content'] [data-slot='dialog-footer']) {
      flex-direction: column-reverse;
    }

    :global([data-slot='dialog-content'] [data-slot='dialog-footer'] button) {
      width: 100%;
      min-height: 44px;
    }
  }
</style>
