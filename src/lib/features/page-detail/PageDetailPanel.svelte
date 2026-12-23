<script lang="ts">
  import {
    getPageDetail,
    getPagespeedScore,
    recrawlPage,
    runSeoAudit,
    suggestFix,
    getSettings,
  } from '#lib/api/index.ts';
  import { toast } from 'svelte-sonner';
  import {
    getCruxRecord,
    cruxRating,
    cruxRatingColor,
    formatCruxMs,
    formatCruxCls,
  } from '#lib/api/crux.ts';
  import type {
    PageLink,
    PageSpeedData,
    CruxRecord,
    CrawlResult,
    SeoAuditResult,
    FixSuggestion,
  } from '#lib/api/types.ts';
  import { m } from '#lib/paraglide/messages.js';
  import { fade, fly } from 'svelte/transition';
  import { cubicIn, cubicOut } from 'svelte/easing';
  import { phone, reducedMotion } from '#lib/responsive.svelte.ts';
  import { getLocale } from '#lib/paraglide/runtime.js';
  import {
    translateIssueName,
    translateIssueMessage,
    translateIssueWhy,
    translateIssueFix,
    translateIssueExpected,
    parseIssueParams,
    translateSeverity,
  } from '#lib/i18n-issues.ts';
  import { localizeSeoCheck } from '#lib/seo-checks.ts';
  import type { LocalizedCheck } from '#lib/seo-checks.ts';
  import { seoScoreColor, seoCategoryGains } from '#lib/seo-ui.ts';
  import {
    ArrowLeft,
    X,
    Copy,
    Check,
    Gauge,
    Loader2,
    RotateCw,
    Users,
    Share2,
    ChevronDown,
    ScanSearch,
    Sparkles,
    FlaskConical,
  } from '@lucide/svelte';
  import * as Tabs from '#lib/components/ui/tabs/index.js';
  import { Card, CardContent, CardHeader } from '#lib/components/ui/card/index.js';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Skeleton } from '#lib/components/ui/skeleton/index.js';
  import { Badge } from '#lib/components/ui/badge/index.js';
  import {
    Tooltip,
    TooltipTrigger,
    TooltipContent,
    TooltipProvider,
  } from '#lib/components/ui/tooltip/index.js';
  import {
    Accordion,
    AccordionItem,
    AccordionHeader,
    AccordionTrigger,
    AccordionContent,
  } from '#lib/components/ui/accordion/index.js';
  import { Alert } from '#lib/components/ui/alert/index.js';
  import { Popover, PopoverTrigger, PopoverContent } from '#lib/components/ui/popover/index.js';
  import { Progress } from '#lib/components/ui/progress/index.js';
  import { cn } from '#lib/utils.js';
  import LinksSection from './sections/LinksSection.svelte';
  import ElementReferencePanel from './ElementReferencePanel.svelte';
  import { getElementReference } from '#lib/data/html-elements.ts';
  import type { ElementReference } from '#lib/data/html-elements.ts';
  import {
    extractionValues,
    parseExtractionGroups,
    runPageCustomExtraction,
    getCustomExtractions,
    saveCustomExtractions,
  } from '#lib/api/extraction.ts';
  import type {
    CustomExtraction,
    ExtractionRunResult,
    SelectorType,
    ExtractionMode,
  } from '#lib/api/types.ts';
  import { Input } from '#lib/components/ui/input/index.js';
  import { Label } from '#lib/components/ui/label/index.js';
  import * as Select from '#lib/components/ui/select/index.js';

  let {
    pageId = $bindable(''),
    onClose,
  }: {
    pageId: string;
    onClose: () => void;
  } = $props();

  let detail = $state<any>(null);
  let links = $state<PageLink[]>([]);
  let loading = $state(false);
  let error = $state('');
  let activeTab = $state<'overview' | 'links' | 'preview'>('overview');
  let pagespeed = $state<PageSpeedData | null>(null);
  let pagespeedLoading = $state(false);
  let pagespeedError = $state('');
  let crux = $state<CruxRecord | null>(null);
  let cruxLoading = $state(false);
  let cruxError = $state('');
  let seoAudit = $state<SeoAuditResult | null>(null);
  let seoLoading = $state(false);
  let seoError = $state('');
  let recrawling = $state(false);
  let extractionRules = $state<CustomExtraction[]>([]);
  let selectedExtractionRule = $state('');
  let extractionRunning = $state(false);
  let extractionError = $state('');
  let extractionPreview = $state<ExtractionRunResult[]>([]);
  let draftExtraction = $state(false);
  let draftName = $state('');
  let draftType = $state<SelectorType>('css');
  let draftMode = $state<ExtractionMode>('text');
  let draftSelector = $state('');
  let draftAttribute = $state('');
  let detailSeq = 0;
  let panel = $state<HTMLDivElement | null>(null);
  let returnFocus: HTMLElement | null = null;
  let focusActive = false;

  $effect(() => {
    if (pageId && !focusActive) {
      focusActive = true;
      returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      requestAnimationFrame(() => panel?.focus());
    } else if (!pageId && focusActive) {
      focusActive = false;
      returnFocus?.focus({ preventScroll: true });
      returnFocus = null;
    }
  });

  $effect(() => {
    if (!pageId) return;
    const previousOverflow = document.documentElement.style.overflow;
    document.documentElement.style.overflow = 'hidden';
    return () => {
      document.documentElement.style.overflow = previousOverflow;
    };
  });

  $effect(() => () => returnFocus?.focus({ preventScroll: true }));

  function handleDialogKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
      return;
    }
    if (event.key !== 'Tab' || !panel) return;
    const focusable = Array.from(
      panel.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
      )
    ).filter((element) => element.getClientRects().length > 0);
    const first = focusable[0];
    const last = focusable.at(-1);
    if (!first || !last) {
      event.preventDefault();
      panel.focus();
      return;
    }
    if (event.shiftKey && (document.activeElement === first || document.activeElement === panel)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  $effect(() => {
    if (pageId) loadDetail();
    else {
      detail = null;
      links = [];
      activeTab = 'overview';
      pagespeed = null;
      pagespeedError = '';
      crux = null;
      cruxError = '';
      seoAudit = null;
      seoError = '';
    }
  });

  async function loadDetail(preserveTab = false) {
    const seq = ++detailSeq;
    error = '';
    if (!preserveTab) {
      loading = true;
      activeTab = 'overview';
      pagespeed = null;
      pagespeedError = '';
      crux = null;
      cruxError = '';
      seoAudit = null;
      seoError = '';
    }
    try {
      const result = await getPageDetail(pageId);
      if (seq !== detailSeq) return;
      detail = result.page;
      links = dedupeLinks(result.links);
      if (!preserveTab) {
        extractionRules = await getCustomExtractions(detail.project_id);
        selectedExtractionRule = extractionRules[0]?.id ?? '';
        extractionPreview = [];
        extractionError = '';
        draftExtraction = extractionRules.length === 0;
      }
      pagespeed = parsePagespeed(detail?.pagespeed_json);
      if (detail?.seo_audit_json) seoAudit = parseSeoAudit(detail.seo_audit_json);
    } catch (e) {
      if (seq === detailSeq) error = String(e);
    } finally {
      if (seq === detailSeq) loading = false;
    }
  }

  async function recrawlCurrent() {
    if (!pageId || recrawling) return;
    recrawling = true;
    try {
      await recrawlPage(pageId);
      await loadDetail(true);
      toast.success(m['recrawl.page_done']());
    } catch (e) {
      toast.error(`${m['recrawl.page_failed']()}: ${String(e)}`);
    } finally {
      recrawling = false;
    }
  }

  function dedupeLinks(linkList: PageLink[]): PageLink[] {
    const seen = new Set<string>();
    return linkList.filter((l) => {
      if (seen.has(l.to_url)) return false;
      seen.add(l.to_url);
      return true;
    });
  }

  function parseSeoAudit(json: string): SeoAuditResult | null {
    try {
      return JSON.parse(json);
    } catch {
      return null;
    }
  }

  async function reRunSeoAudit() {
    if (!pageId) return;
    seoLoading = true;
    seoError = '';
    try {
      seoAudit = await runSeoAudit(pageId);
      if (seoAudit) {
        detail.seo_score = seoAudit.score;
        detail.seo_audit_json = JSON.stringify(seoAudit);
      }
    } catch (e) {
      seoError = String(e);
    } finally {
      seoLoading = false;
    }
  }

  function parsePagespeed(json: string | null): any | null {
    if (!json) return null;
    try {
      return JSON.parse(json);
    } catch {
      return null;
    }
  }

  async function runPagespeedAudit() {
    if (!detail?.url) return;
    pagespeedLoading = true;
    pagespeedError = '';
    try {
      pagespeed = await getPagespeedScore(detail.project_id, detail.url);
      if (pagespeed?.score != null) {
        detail.pagespeed_score = pagespeed.score;
        detail.pagespeed_json = JSON.stringify(pagespeed);
      }
    } catch (e) {
      pagespeedError = String(e);
    } finally {
      pagespeedLoading = false;
    }
  }

  async function runCruxAudit() {
    if (!detail?.url) return;
    cruxLoading = true;
    cruxError = '';
    try {
      crux = await getCruxRecord(detail.project_id, detail.url);
    } catch (e) {
      cruxError = String(e);
    } finally {
      cruxLoading = false;
    }
  }

  function scoreColor(score: number): string {
    if (score >= 90) return 'var(--success)';
    if (score >= 50) return 'var(--warning)';
    return 'var(--danger)';
  }

  function readabilityLabel(score: number): string {
    if (score >= 70) return m['dashboard.readability.easy']();
    if (score >= 40) return m['dashboard.readability.medium']();
    return m['dashboard.readability.hard']();
  }

  function readabilityColor(score: number): string {
    if (score >= 70) return 'var(--success)';
    if (score >= 40) return 'var(--warning)';
    return 'var(--danger)';
  }

  let copiedField = $state('');
  async function copyToClipboard(text: string, field: string) {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.left = '-9999px';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
      }
      copiedField = field;
      setTimeout(() => {
        if (copiedField === field) copiedField = '';
      }, 1500);
    } catch {
      copiedField = '';
    }
  }

  function parseIssues(json: string | null): any[] {
    if (!json) return [];
    try {
      return JSON.parse(json);
    } catch {
      return [];
    }
  }

  const allIssues = $derived(parseIssues(detail?.semantic_issues_json));

  type IssueFilter = 'all' | 'error' | 'warning' | 'info';
  let issueFilter = $state<IssueFilter>('error');
  const detailIssues = $derived(
    allIssues.filter((i: any) => (issueFilter === 'all' ? true : i.severity === issueFilter))
  );

  let aiLoading = $state<Record<string, boolean>>({});
  let aiResults = $state<Record<string, FixSuggestion | null>>({});
  let aiError = $state<Record<string, string>>({});

  async function suggestAiFix(check: {
    id: string;
    message: string;
    guidance: string;
    evidence?: string | null;
    examples?: any[];
  }) {
    if (aiLoading[check.id]) return;
    aiLoading[check.id] = true;
    aiResults[check.id] = null;
    aiError[check.id] = '';
    try {
      const settings = await getSettings();
      if (settings.ai_enabled !== 'true') {
        throw m['detail.ai_not_enabled']();
      }
      const result = await suggestFix({
        checkId: check.id,
        checkMessage: check.message,
        checkGuidance: check.guidance,
        elementSnippet: check.examples?.[0]?.snippet ?? check.examples?.[0]?.element ?? null,
        language: getLocale(),
      });
      aiResults[check.id] = result;
    } catch (e) {
      aiResults[check.id] = null;
      aiError[check.id] = String(e);
    } finally {
      aiLoading[check.id] = false;
    }
  }

  let expandedRef = $state<Set<number>>(new Set());

  function toggleRef(index: number) {
    const next = new Set(expandedRef);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    expandedRef = next;
  }

  function elementTag(element: string | null | undefined): string | null {
    if (!element) return null;
    const match = element.match(/^<([a-zA-Z][a-zA-Z0-9-]*)>/);
    return match ? match[1].toLowerCase() : null;
  }

  function elementReference(issue: any): { tag: string; reference: ElementReference } | null {
    const tag = elementTag(issue?.element);
    if (!tag) return null;
    const reference = getElementReference(tag);
    return reference ? { tag, reference } : null;
  }

  function parseHreflang(json: string | null): { lang: string; href: string }[] {
    if (!json) return [];
    try {
      const parsed = JSON.parse(json);
      if (!Array.isArray(parsed)) return [];
      const seen = new Set<string>();
      const out: { lang: string; href: string }[] = [];
      for (const hl of parsed) {
        if (!hl || typeof hl.href !== 'string') continue;
        if (seen.has(hl.href)) continue;
        seen.add(hl.href);
        out.push({ lang: String(hl.lang ?? ''), href: hl.href });
      }
      return out;
    } catch {
      return [];
    }
  }

  function parseOg(json: string | null): any {
    if (!json) return {};
    try {
      return JSON.parse(json);
    } catch {
      return {};
    }
  }

  function extractionDraft(): CustomExtraction {
    return {
      id: crypto.randomUUID(),
      name: draftName.trim() || 'draft',
      selector_type: draftType,
      selector: draftSelector.trim(),
      mode: draftMode,
      attribute: draftMode === 'attribute' ? draftAttribute.trim() || null : null,
      position: extractionRules.length,
    };
  }

  async function runExtraction(apply: boolean, refresh = false) {
    if (!detail || extractionRunning) return;
    extractionRunning = true;
    extractionError = '';
    try {
      let rules: CustomExtraction[] | undefined;
      if (draftExtraction) {
        if (!draftName.trim() || !draftSelector.trim()) {
          extractionError = m['extraction.draft_required']();
          return;
        }
        if (apply) {
          extractionRules = await saveCustomExtractions(detail.project_id, [
            ...extractionRules,
            extractionDraft(),
          ]);
          selectedExtractionRule = extractionRules.at(-1)?.id ?? '';
          draftExtraction = false;
          rules = undefined;
        } else {
          rules = [extractionDraft()];
        }
      } else if (selectedExtractionRule) {
        rules = extractionRules.filter((rule) => rule.id === selectedExtractionRule);
      }
      const run = await runPageCustomExtraction(pageId, rules, refresh, apply);
      extractionPreview = run.results;
      if (apply) await loadDetail();
    } catch (e) {
      extractionError = String(e);
    } finally {
      extractionRunning = false;
    }
  }

  function ogFields(og: any): { key: string; value: string }[] {
    const out: { key: string; value: string }[] = [];
    const mapping: [string, string][] = [
      ['og:title', og.og_title],
      ['og:description', og.og_description],
      ['og:image', og.og_image],
      ['og:image:alt', og.og_image_alt],
      ['og:type', og.og_type],
      ['og:url', og.og_url],
      ['og:site_name', og.og_site_name],
      ['twitter:card', og.twitter_card],
      ['twitter:title', og.twitter_title],
      ['twitter:description', og.twitter_description],
      ['twitter:image', og.twitter_image],
    ];
    for (const [key, value] of mapping) {
      if (value) out.push({ key, value: String(value) });
    }
    return out;
  }

  function statusBadgeVariant(code: number): 'default' | 'warning' | 'destructive' {
    if (code >= 500) return 'destructive';
    if (code >= 400) return 'warning';
    return 'default';
  }

  function statusText(detail: CrawlResult): string {
    if (detail.blocked) return m['detail.status.blocked']();
    return detail.status_code != null ? String(detail.status_code) : '—';
  }

  function severityBadgeVariant(severity: string): 'default' | 'warning' | 'destructive' {
    if (severity === 'error') return 'destructive';
    if (severity === 'warning') return 'warning';
    return 'default';
  }

  function seoCategoryLabel(category: string): string {
    const labels: Record<string, () => string> = {
      meta: m['seo.category.meta'],
      technical: m['seo.category.technical'],
      social: m['seo.category.social'],
      accessibility: m['seo.category.accessibility'],
      semantic_html: m['seo.category.semantic_html'],
      performance: m['seo.category.performance'],
      ai_readability: m['seo.category.ai_readability'],
      sxo: m['seo.category.sxo'],
      security: m['seo.category.security'],
      compliance: m['seo.category.compliance'],
    };
    return labels[category]?.() ?? category;
  }

  function seoPriorityLabel(priority: string): string {
    const labels: Record<string, () => string> = {
      critical: m['seo.priority.critical'],
      important: m['seo.priority.important'],
      minor: m['seo.priority.minor'],
    };
    return labels[priority]?.() ?? priority;
  }

  function localizeFix(fix: {
    id: string;
    message: string;
    guidance: string;
    evidence?: string | null;
  }): LocalizedCheck {
    return localizeSeoCheck(fix.id, fix.message, fix.guidance, fix.evidence);
  }

  const failedChecksByCategory = $derived(
    seoAudit
      ? seoAudit.checks.reduce<Record<string, typeof seoAudit.checks>>((acc, check) => {
          if (check.passed) return acc;
          (acc[check.category] ??= []).push(check);
          return acc;
        }, {})
      : {}
  );

  const categoryGains = $derived(seoAudit ? seoCategoryGains(seoAudit.categories) : {});
</script>

{#if pageId}
  <div class="detail-layer">
    <button
      type="button"
      class="detail-backdrop"
      tabindex="-1"
      aria-label={m['detail.close']()}
      onclick={onClose}
      in:fade={{ duration: reducedMotion.current ? 0 : 200, easing: cubicOut }}
      out:fade={{ duration: reducedMotion.current ? 0 : 140, easing: cubicIn }}
    ></button>
    <div
      class="fullpage"
      in:fly={{
        x: phone.current ? 0 : 48,
        y: phone.current ? 24 : 0,
        duration: reducedMotion.current ? 0 : 320,
        easing: cubicOut,
      }}
      out:fly={{
        x: phone.current ? 0 : 32,
        y: phone.current ? 16 : 0,
        duration: reducedMotion.current ? 0 : 160,
        easing: cubicIn,
      }}
      role="dialog"
      aria-modal="true"
      aria-labelledby={detail ? 'page-detail-title' : undefined}
      aria-label={m['detail.page_details']()}
      tabindex="-1"
      bind:this={panel}
      onkeydown={handleDialogKeydown}
    >
      <header class="fullpage-header">
        <div class="header-left">
          <Button variant="outline" size="sm" class="flex-shrink-0 gap-1.5" onclick={onClose}>
            <ArrowLeft class="size-4" />
            <span class="back-label">{m['detail.back']()}</span>
          </Button>
          {#if detail}
            <TooltipProvider>
              <Tooltip>
                <TooltipTrigger>
                  <h3 class="page-url" id="page-detail-title">
                    {detail.url}
                  </h3>
                </TooltipTrigger>
                <TooltipContent>
                  {detail.url}
                </TooltipContent>
              </Tooltip>
            </TooltipProvider>
          {/if}
        </div>
        <div class="header-right">
          {#if detail}
            <Badge variant={statusBadgeVariant(detail.status_code)}>{statusText(detail)}</Badge>
            <span class="header-meta">
              {detail.size_bytes ? `${(detail.size_bytes / 1024).toFixed(1)} KB` : ''}
            </span>
            <span class="header-meta">{detail.load_time_ms ? `${detail.load_time_ms}ms` : ''}</span>
            <Button
              variant="outline"
              size="sm"
              class="gap-1.5"
              onclick={recrawlCurrent}
              disabled={recrawling}
              aria-label={m['recrawl.page']()}
              title={m['recrawl.page_hint']()}
            >
              <RotateCw class={cn('size-3.5', recrawling && 'animate-spin')} />
              <span class="recrawl-label">{m['recrawl.page']()}</span>
            </Button>
          {/if}
          <Button
            variant="ghost"
            size="icon-sm"
            onclick={onClose}
            aria-label={m['detail.close']()}
            title={m['detail.close']()}
          >
            <X class="size-4" />
          </Button>
        </div>
      </header>

      <Tabs.Root bind:value={activeTab} class="flex min-h-0 flex-1 flex-col gap-0 overflow-hidden">
        <Tabs.List
          variant="line"
          class="detail-tabs flex-shrink-0 rounded-none border-b border-border px-4"
        >
          <Tabs.Trigger value="overview">{m['detail.overview']()}</Tabs.Trigger>
          <Tabs.Trigger value="links">
            {m['detail.links']({ count: links.length.toString() })}
          </Tabs.Trigger>
        </Tabs.List>

        {#if loading}
          <Tabs.Content value="overview" class="min-h-0 flex-1 overflow-hidden">
            <div class="fullpage-body">
              <div class="overview-grid">
                {#each [0, 1] as i (i)}
                  <Card size="sm">
                    <CardHeader class="pb-2">
                      <Skeleton class="h-3.5 w-28" />
                    </CardHeader>
                    <CardContent class="flex flex-col gap-3">
                      {#each [0, 1, 2, 3] as j (j)}
                        <div class="flex flex-col gap-1.5">
                          <Skeleton class="h-2.5 w-16" />
                          <Skeleton class="h-4 w-full" />
                        </div>
                      {/each}
                    </CardContent>
                  </Card>
                {/each}
              </div>
            </div>
          </Tabs.Content>
        {:else if error}
          <div class="fullpage-error">
            <Alert variant="destructive">
              {error}
            </Alert>
          </div>
        {:else if detail}
          <Tabs.Content value="overview" class="min-h-0 flex-1 overflow-hidden">
            <div class="fullpage-body">
              <Accordion type="single" class="w-full max-w-[1200px] mx-auto">
                <AccordionItem value="seo-meta">
                  <AccordionHeader>
                    <AccordionTrigger>{m['detail.seo_meta']()}</AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render seoMetaContent()}
                  </AccordionContent>
                </AccordionItem>

                <AccordionItem value="seo-audit" class="overview-full">
                  <AccordionHeader>
                    <AccordionTrigger>
                      <span class="inline-flex items-center gap-2">
                        <ScanSearch class="size-4" />
                        {m['seo.label']()}
                        {#if seoAudit}
                          <span class="seo-chip" style="color: {seoScoreColor(seoAudit.score)}">
                            {Math.round(seoAudit.score)} · {seoAudit.grade}
                          </span>
                        {:else if detail?.seo_score != null}
                          <span class="seo-chip" style="color: {seoScoreColor(detail.seo_score)}">
                            {Math.round(detail.seo_score)}
                          </span>
                        {/if}
                      </span>
                    </AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render seoContent()}
                  </AccordionContent>
                </AccordionItem>

                <AccordionItem value="crawl-info">
                  <AccordionHeader>
                    <AccordionTrigger>{m['detail.crawl_info']()}</AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render crawlInfoContent()}
                  </AccordionContent>
                </AccordionItem>

                <AccordionItem value="pagespeed" class="overview-full">
                  <AccordionHeader>
                    <AccordionTrigger>
                      <span class="inline-flex items-center gap-2">
                        <Gauge class="size-4" />
                        {m['detail.pagespeed']()}
                        {#if pagespeed?.score != null}
                          <span class="pagespeed-chip" style="color: {scoreColor(pagespeed.score)}">
                            {pagespeed.score}
                          </span>
                        {/if}
                      </span>
                    </AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render pagespeedContent()}
                  </AccordionContent>
                </AccordionItem>

                <AccordionItem value="crux" class="overview-full">
                  <AccordionHeader>
                    <AccordionTrigger>
                      <span class="inline-flex items-center gap-2">
                        <Users class="size-4" />
                        {m['detail.crux']()}
                        {#if crux}
                          <span
                            class="pagespeed-chip"
                            style="color: {cruxRatingColor(cruxRating('lcp', crux.lcp_p75_ms))}"
                          >
                            {m['detail.crux_field']()}
                          </span>
                        {/if}
                      </span>
                    </AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render cruxContent()}
                  </AccordionContent>
                </AccordionItem>

                {#if parseHreflang(detail.hreflang_json).length > 0}
                  <AccordionItem value="hreflang">
                    <AccordionHeader>
                      <AccordionTrigger>{m['detail.hreflang']()}</AccordionTrigger>
                    </AccordionHeader>
                    <AccordionContent>
                      {@render hreflangContent()}
                    </AccordionContent>
                  </AccordionItem>
                {/if}

                {@const og = parseOg(detail.og_json)}
                {#if ogFields(og).length > 0}
                  <AccordionItem value="social">
                    <AccordionHeader>
                      <AccordionTrigger>
                        <span class="inline-flex items-center gap-2">
                          <Share2 class="size-4" />
                          {m['detail.social']()}
                        </span>
                      </AccordionTrigger>
                    </AccordionHeader>
                    <AccordionContent>
                      {@render socialContent()}
                    </AccordionContent>
                  </AccordionItem>
                {/if}

                <AccordionItem value="extractions">
                  <AccordionHeader>
                    <AccordionTrigger>{m['detail.custom_extractions']()}</AccordionTrigger>
                  </AccordionHeader>
                  <AccordionContent>
                    {@render extractionsContent()}
                  </AccordionContent>
                </AccordionItem>

                {#if allIssues.length > 0}
                  <AccordionItem value="semantic-issues" class="overview-full">
                    <AccordionHeader>
                      <AccordionTrigger>
                        {m['detail.semantic_issues']({
                          count: allIssues.length.toString(),
                        })}
                      </AccordionTrigger>
                    </AccordionHeader>
                    <AccordionContent>
                      {@render issuesContent()}
                    </AccordionContent>
                  </AccordionItem>
                {/if}
              </Accordion>
            </div>
          </Tabs.Content>

          <Tabs.Content value="links" class="min-h-0 flex-1 overflow-hidden">
            <LinksSection {links} />
          </Tabs.Content>
        {/if}
      </Tabs.Root>
    </div>
  </div>
{/if}

{#snippet seoMetaContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-2 pt-4">
      <div class="field">
        <span class="field-label">{m['detail.title']()}</span>
        <span class="field-value">{detail.title || m['detail.missing']()}</span>
      </div>
      <div class="field">
        <span class="field-label">{m['detail.meta_description']()}</span>
        <span class="field-value">{detail.meta_description || m['detail.missing']()}</span>
      </div>
      <div class="field">
        <span class="field-label">{m['detail.h1']()}</span>
        <span class="field-value">{detail.h1 || m['detail.missing']()}</span>
      </div>
      <div class="field-row">
        <div class="field">
          <span class="field-label">{m['detail.canonical']()}</span>
          <span class="field-value">{detail.canonical || m['detail.none']()}</span>
        </div>
        <div class="field">
          <span class="field-label">{m['detail.html_lang']()}</span>
          <span class="field-value">{detail.html_lang || m['detail.none']()}</span>
        </div>
      </div>
      <div class="field">
        <span class="field-label">{m['detail.indexable']()}</span>
        <span class="field-value">
          {detail.is_indexable === true
            ? m['detail.yes']()
            : detail.is_indexable === false
              ? m['detail.no']()
              : m['detail.unknown']()}
        </span>
      </div>
    </CardContent>
  </Card>
{/snippet}

{#snippet seoContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-4 pt-4">
      {#if seoLoading}
        <div class="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 class="size-4 animate-spin" />
          {m['seo.running']()}
        </div>
      {:else if seoError}
        <Alert variant="destructive">{seoError}</Alert>
        <div>
          <Button variant="outline" size="sm" class="gap-1.5" onclick={reRunSeoAudit}>
            <RotateCw class="size-3.5" />
            {m['seo.run']()}
          </Button>
        </div>
      {:else if seoAudit}
        <div class="seo-head-row">
          <div class="seo-score" style="--seo-color: {seoScoreColor(seoAudit.score)}">
            <span class="seo-score-value">{Math.round(seoAudit.score)}</span>
            <span class="seo-score-grade">{seoAudit.grade}</span>
          </div>
          <div class="seo-categories">
            {#each seoAudit.categories as cat (cat.category)}
              <div class="seo-category">
                <div class="seo-category-head">
                  <span class="seo-category-name">{seoCategoryLabel(cat.category)}</span>
                  {#if cat.score !== null}
                    <span class="seo-category-score" style="color: {seoScoreColor(cat.score)}">
                      {Math.round(cat.score)}
                    </span>
                  {:else}
                    <span class="seo-category-score seo-category-na">N/A</span>
                  {/if}
                </div>
                {#if cat.score !== null}
                  <Progress value={cat.score} max={100} class="h-1.5" />
                  <span class="seo-category-meta">
                    {cat.passed_checks}/{cat.total_checks}
                  </span>
                {:else}
                  <span class="seo-category-meta">—</span>
                {/if}
              </div>
            {/each}
          </div>
        </div>

        {#if seoAudit.priority_fixes.length > 0}
          <div>
            <h4 class="seo-section-title">{m['seo.priority_fixes']()}</h4>
            <div class="seo-fix-list">
              {#each seoAudit.priority_fixes as fix (fix.id)}
                {@const localized = localizeFix(fix)}
                <div class="seo-fix seo-fix-{fix.priority}">
                  <Badge
                    variant={fix.priority === 'critical'
                      ? 'destructive'
                      : fix.priority === 'important'
                        ? 'warning'
                        : 'default'}
                  >
                    {seoPriorityLabel(fix.priority)}
                  </Badge>
                  <div class="seo-fix-body">
                    <span class="seo-fix-message">{localized.message}</span>
                    <span class="seo-fix-guidance">{localized.guidance}</span>
                    {#if localized.why}
                      <div class="seo-fix-line">
                        <span class="seo-fix-label">{m['seo.why']()}</span>
                        <span class="seo-fix-text">{localized.why}</span>
                      </div>
                    {/if}
                    {#if localized.fix}
                      <div class="seo-fix-line">
                        <span class="seo-fix-label">{m['seo.fix']()}</span>
                        <span class="seo-fix-text">{localized.fix}</span>
                      </div>
                    {/if}
                    {#if fix.examples?.length}
                      <div class="seo-examples">
                        {#each fix.examples.slice(0, 3) as ex, i (i)}
                          <div class="seo-example">
                            {#if ex.element}
                              <code class="seo-example-element">{ex.element}</code>
                            {/if}
                            {#if ex.snippet}
                              <pre class="seo-example-snippet"><code>{ex.snippet}</code></pre>
                            {/if}
                            {#if ex.xpath}
                              <button
                                type="button"
                                class="seo-example-xpath"
                                onclick={() =>
                                  copyToClipboard(ex.xpath ?? '', `pf-xpath-${fix.id}-${i}`)}
                              >
                                <Copy class="size-3" />
                                <code>{ex.xpath}</code>
                              </button>
                            {/if}
                          </div>
                        {/each}
                      </div>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        {#if Object.keys(failedChecksByCategory).length > 0}
          <div>
            <h4 class="seo-section-title">{m['seo.areas_to_improve']()}</h4>
            <div class="seo-areas">
              {#each Object.entries(failedChecksByCategory) as [category, checks] (category)}
                <div class="seo-area-group">
                  <div class="seo-area-head">
                    <span class="seo-area-name">{seoCategoryLabel(category)}</span>
                    {#if (categoryGains[category] ?? 0) > 0.5}
                      <Badge
                        variant="outline"
                        class="seo-gain-badge"
                        title={m['seo.potential_gain']()}
                      >
                        +{categoryGains[category].toFixed(0)}
                        {m['seo.points']()}
                      </Badge>
                    {/if}
                    <Badge variant="outline">{checks.length}</Badge>
                  </div>
                  <div class="seo-area-list">
                    {#each checks as check (check.id)}
                      {@const localized = localizeSeoCheck(
                        check.id,
                        check.message,
                        check.guidance,
                        check.evidence
                      )}
                      <div class="seo-area-item">
                        <span class="seo-area-message">{localized.message}</span>
                        <span class="seo-area-guidance">{localized.guidance}</span>
                        {#if localized.why && !check.passed}
                          <div class="seo-fix-line">
                            <span class="seo-fix-label">{m['seo.why']()}</span>
                            <span class="seo-fix-text">{localized.why}</span>
                          </div>
                        {/if}
                        {#if (localized.fix || localized.expected) && !check.passed}
                          <div class="seo-fix-block">
                            {#if localized.fix}
                              <div class="seo-fix-line">
                                <span class="seo-fix-label">{m['seo.fix']()}</span>
                                <span class="seo-fix-text">{localized.fix}</span>
                              </div>
                            {/if}
                            {#if localized.expected}
                              <div class="seo-fix-line">
                                <span class="seo-fix-label">{m['seo.expected']()}</span>
                                <pre class="seo-expected-code"><code>{localized.expected}</code
                                  ></pre>
                              </div>
                            {/if}
                          </div>
                        {/if}
                        {#if check.examples?.length}
                          <div class="seo-examples">
                            {#each check.examples.slice(0, 3) as ex, i (i)}
                              <div class="seo-example">
                                {#if ex.element}
                                  <code class="seo-example-element">{ex.element}</code>
                                {/if}
                                {#if ex.snippet}
                                  <pre class="seo-example-snippet"><code>{ex.snippet}</code></pre>
                                {/if}
                                {#if ex.xpath}
                                  <button
                                    type="button"
                                    class="seo-example-xpath"
                                    onclick={() =>
                                      copyToClipboard(ex.xpath ?? '', `xpath-${check.id}-${i}`)}
                                  >
                                    <Copy class="size-3" />
                                    <code>{ex.xpath}</code>
                                  </button>
                                {/if}
                              </div>
                            {/each}
                          </div>
                        {/if}
                        {#if !check.passed}
                          <div class="seo-ai-row">
                            <Button
                              variant="outline"
                              size="sm"
                              class="gap-1.5"
                              onclick={() => suggestAiFix(check)}
                              disabled={aiLoading[check.id]}
                            >
                              {#if aiLoading[check.id]}
                                <Loader2 class="size-3.5 animate-spin" />
                                {m['seo.suggest_fix_loading']()}
                              {:else}
                                <Sparkles class="size-3.5" />
                                {m['seo.suggest_fix']()}
                              {/if}
                            </Button>
                            {#if aiResults[check.id]}
                              <div class="seo-ai-result">
                                <div class="seo-ai-suggestion">
                                  {aiResults[check.id]!.suggestion}
                                </div>
                                {#if aiResults[check.id]!.corrected_html}
                                  <pre class="seo-ai-html"><code
                                      >{aiResults[check.id]!.corrected_html}</code
                                    ></pre>
                                {/if}
                              </div>
                            {/if}
                            {#if aiError[check.id]}
                              <span class="seo-ai-error">{aiError[check.id]}</span>
                            {/if}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        <div class="flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={reRunSeoAudit}
            disabled={seoLoading}
          >
            <RotateCw class="size-3.5" />
            {m['seo.rerun']()}
          </Button>
        </div>
      {:else}
        <p class="text-sm text-muted-foreground">{m['seo.empty']()}</p>
        <div>
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={reRunSeoAudit}
            disabled={seoLoading}
          >
            <ScanSearch class="size-3.5" />
            {m['seo.run']()}
          </Button>
        </div>
      {/if}
    </CardContent>
  </Card>
{/snippet}

{#snippet crawlInfoContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-2 pt-4">
      <div class="field-row stats-row">
        <div class="field">
          <span class="field-label">{m['detail.status']()}</span>
          <Badge variant={statusBadgeVariant(detail.status_code)}>{statusText(detail)}</Badge>
        </div>
        <div class="field">
          <span class="field-label">{m['detail.depth']()}</span>
          <span class="field-value">{detail.depth}</span>
        </div>
        <div class="field">
          <span class="field-label">{m['detail.size']()}</span>
          <span class="field-value">
            {detail.size_bytes ? `${(detail.size_bytes / 1024).toFixed(1)} KB` : '-'}
          </span>
        </div>
        <div class="field">
          <span class="field-label">{m['detail.load_time']()}</span>
          <span class="field-value">{detail.load_time_ms ? `${detail.load_time_ms}ms` : '-'}</span>
        </div>
      </div>
      {#if detail.load_time_ms !== undefined}
        <div class="flex items-center gap-2">
          <span class="field-label">{m['detail.load_time']()}</span>
          <Progress
            value={Math.min(100, (detail.load_time_ms / 10000) * 100)}
            max={100}
            class="flex-1"
          />
        </div>
      {/if}
      {#if detail.readability_score != null}
        <div class="flex items-center gap-2">
          <span class="field-label">{m['dashboard.readability.label']()}</span>
          <Progress value={detail.readability_score} max={100} class="flex-1" />
          <span
            class="readability-value"
            style="color: {readabilityColor(detail.readability_score)}"
          >
            {Math.round(detail.readability_score)} · {readabilityLabel(detail.readability_score)}
          </span>
        </div>
      {/if}
      {#if detail.parent_url}
        <div class="field">
          <span class="field-label">{m['detail.discovered_from']()}</span>
          <a href={detail.parent_url} target="_blank" rel="noreferrer" class="field-value">
            {detail.parent_url}
          </a>
        </div>
      {/if}
    </CardContent>
  </Card>
{/snippet}

{#snippet hreflangContent()}
  <Card size="sm">
    <CardContent class="pt-4">
      <div class="hreflang-list">
        {#each parseHreflang(detail.hreflang_json) as hl (hl.href)}
          <span class="hreflang-tag">{hl.lang}: {hl.href}</span>
        {/each}
      </div>
    </CardContent>
  </Card>
{/snippet}

{#snippet extractionsContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-3 pt-4">
      {#each parseExtractionGroups(detail.custom_extractions_json) as entry (entry.name)}
        <div class="extraction-row">
          <span class="extraction-name">{entry.name}</span>
          <div class="extraction-value">
            {#if entry.values.length === 0}
              {m['detail.no_value']()}
            {:else}
              <ol class="extraction-values">
                {#each entry.values as value, index (`${index}-${value}`)}
                  <li>{value}</li>
                {/each}
              </ol>
            {/if}
          </div>
        </div>
      {/each}
      {#if detail.extraction_html_truncated}
        <p class="test-error">{m['extraction.truncated_warning']()}</p>
      {/if}
      <div class="page-extraction-form">
        <div class="grid gap-1.5">
          <Label for="page-extraction-rule">{m['extraction.rule']()}</Label>
          <Select.Root
            type="single"
            value={draftExtraction ? '__new__' : selectedExtractionRule}
            onValueChange={(value) => {
              draftExtraction = value === '__new__';
              if (!draftExtraction) selectedExtractionRule = value;
              extractionPreview = [];
            }}
          >
            <Select.Trigger id="page-extraction-rule" class="w-full">
              <span data-slot="select-value">
                {draftExtraction
                  ? m['extraction.new_rule']()
                  : (extractionRules.find((rule) => rule.id === selectedExtractionRule)?.name ??
                    m['extraction.select_rule']())}
              </span>
            </Select.Trigger>
            <Select.Content>
              {#each extractionRules as rule (rule.id)}
                <Select.Item value={rule.id} label={rule.name} />
              {/each}
              <Select.Item value="__new__" label={m['extraction.new_rule']()} />
            </Select.Content>
          </Select.Root>
        </div>
        {#if draftExtraction}
          <div class="grid gap-1.5">
            <Label for="page-ext-name">{m['extraction.name']()}</Label>
            <Input id="page-ext-name" bind:value={draftName} />
          </div>
          <div class="extraction-draft-grid">
            <Select.Root type="single" bind:value={draftType}>
              <Select.Trigger aria-label={m['extraction.type']()} class="w-full">
                <span data-slot="select-value">{draftType.toUpperCase()}</span>
              </Select.Trigger>
              <Select.Content>
                <Select.Item value="css" label="CSS" />
                <Select.Item value="xpath" label="XPath" />
                <Select.Item value="regex" label="Regex" />
              </Select.Content>
            </Select.Root>
            <Select.Root type="single" bind:value={draftMode}>
              <Select.Trigger aria-label={m['extraction.mode']()} class="w-full">
                <span data-slot="select-value">{draftMode}</span>
              </Select.Trigger>
              <Select.Content>
                <Select.Item value="text" label={m['extraction.mode_text']()} />
                <Select.Item value="attribute" label={m['extraction.mode_attribute']()} />
                <Select.Item value="count" label={m['extraction.mode_count']()} />
              </Select.Content>
            </Select.Root>
          </div>
          <div class="grid gap-1.5">
            <Label for="page-ext-selector">{m['extraction.selector']()}</Label>
            <Input id="page-ext-selector" class="font-mono" bind:value={draftSelector} />
          </div>
          {#if draftMode === 'attribute'}
            <div class="grid gap-1.5">
              <Label for="page-ext-attribute">{m['extraction.attribute']()}</Label>
              <Input id="page-ext-attribute" bind:value={draftAttribute} />
            </div>
          {/if}
        {/if}
        <div class="page-extraction-actions">
          <Button
            variant="outline"
            onclick={() => runExtraction(false)}
            disabled={extractionRunning || (!draftExtraction && !selectedExtractionRule)}
          >
            <FlaskConical class="size-4" />
            {extractionRunning ? m['extraction.testing']() : m['extraction.test']()}
          </Button>
          <Button
            variant="outline"
            onclick={() => runExtraction(false, true)}
            disabled={extractionRunning}
          >
            {m['extraction.refresh_test']()}
          </Button>
          <Button
            onclick={() => runExtraction(true)}
            disabled={extractionRunning || (!draftExtraction && !selectedExtractionRule)}
          >
            {m['extraction.apply_page']()}
          </Button>
          <Button
            variant="outline"
            onclick={() => runExtraction(true, true)}
            disabled={extractionRunning || (!draftExtraction && !selectedExtractionRule)}
          >
            {m['extraction.refresh_apply']()}
          </Button>
        </div>
        {#if extractionError}
          <p class="test-error">{extractionError}</p>
        {/if}
        {#each extractionPreview as result (result.rule_name)}
          <div class="extraction-preview">
            <strong>{result.rule_name}: {result.total}</strong>
            <span class="muted">
              {result.source === 'network'
                ? m['extraction.source_network']()
                : m['extraction.source_stored']()}
            </span>
            {#if result.html_truncated}
              <p class="test-error">{m['extraction.truncated_warning']()}</p>
            {/if}
            <ol class="extraction-values">
              {#each extractionValues(result.value) as value, index (`${index}-${value}`)}
                <li>{value}</li>
              {:else}
                <li>{m['extraction.test_no_match']()}</li>
              {/each}
            </ol>
          </div>
        {/each}
      </div>
    </CardContent>
  </Card>
{/snippet}

{#snippet socialContent()}
  {@const og = parseOg(detail.og_json)}
  <Card size="sm">
    <CardContent class="flex flex-col gap-2 pt-4">
      {#if og.og_image}
        <div class="og-image">
          <img src={og.og_image} alt={og.og_image_alt || ''} loading="lazy" />
        </div>
      {/if}
      {#each ogFields(og) as field (field.key)}
        <div class="field">
          <span class="field-label">{field.key}</span>
          {#if field.key === 'og:image' || field.key === 'og:url' || field.key === 'twitter:image'}
            <a href={field.value} target="_blank" rel="noreferrer" class="field-value">
              {field.value}
            </a>
          {:else}
            <span class="field-value">{field.value}</span>
          {/if}
        </div>
      {/each}
    </CardContent>
  </Card>
{/snippet}

{#snippet pagespeedContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-3 pt-4">
      {#if pagespeedLoading}
        <div class="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 class="size-4 animate-spin" />
          {m['detail.pagespeed_running']()}
        </div>
      {:else if pagespeedError}
        <Alert variant="destructive">{pagespeedError}</Alert>
        <div>
          <Button variant="outline" size="sm" class="gap-1.5" onclick={runPagespeedAudit}>
            <RotateCw class="size-3.5" />
            {m['detail.pagespeed_run']()}
          </Button>
        </div>
      {:else if pagespeed?.score != null}
        <div class="pagespeed-row">
          <div class="pagespeed-score" style="--score-color: {scoreColor(pagespeed.score)}">
            <span class="pagespeed-score-value">{pagespeed.score}</span>
            <span class="pagespeed-score-label">{m['detail.pagespeed_performance']()}</span>
          </div>
          <div class="pagespeed-metrics">
            {#if pagespeed.fcp}
              <div class="field">
                <span class="field-label">{m['detail.pagespeed_fcp']()}</span>
                <span class="field-value">{pagespeed.fcp}</span>
              </div>
            {/if}
            {#if pagespeed.lcp}
              <div class="field">
                <span class="field-label">{m['detail.pagespeed_lcp']()}</span>
                <span class="field-value">{pagespeed.lcp}</span>
              </div>
            {/if}
            {#if pagespeed.cls}
              <div class="field">
                <span class="field-label">{m['detail.pagespeed_cls']()}</span>
                <span class="field-value">{pagespeed.cls}</span>
              </div>
            {/if}
            {#if pagespeed.tbt}
              <div class="field">
                <span class="field-label">{m['detail.pagespeed_tbt']()}</span>
                <span class="field-value">{pagespeed.tbt}</span>
              </div>
            {/if}
            {#if pagespeed.speed_index}
              <div class="field">
                <span class="field-label">{m['detail.pagespeed_speed_index']()}</span>
                <span class="field-value">{pagespeed.speed_index}</span>
              </div>
            {/if}
          </div>
        </div>
        <div class="flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={runPagespeedAudit}
            disabled={pagespeedLoading}
          >
            <RotateCw class="size-3.5" />
            {m['detail.pagespeed_rerun']()}
          </Button>
        </div>
      {:else}
        <p class="text-sm text-muted-foreground">{m['detail.pagespeed_empty']()}</p>
        <div>
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={runPagespeedAudit}
            disabled={pagespeedLoading}
          >
            <Gauge class="size-3.5" />
            {m['detail.pagespeed_run']()}
          </Button>
        </div>
      {/if}
    </CardContent>
  </Card>
{/snippet}

{#snippet cruxContent()}
  <Card size="sm">
    <CardContent class="flex flex-col gap-3 pt-4">
      {#if cruxLoading}
        <div class="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 class="size-4 animate-spin" />
          {m['detail.crux_running']()}
        </div>
      {:else if cruxError && !cruxError.includes('Sin datos de campo')}
        <Alert variant="destructive">{cruxError}</Alert>
        <div>
          <Button variant="outline" size="sm" class="gap-1.5" onclick={runCruxAudit}>
            <RotateCw class="size-3.5" />
            {m['detail.crux_rerun']()}
          </Button>
        </div>
      {:else if crux}
        <div class="pagespeed-metrics">
          {#if crux.lcp_p75_ms != null}
            <div class="field">
              <span class="field-label">{m['detail.crux_lcp']()}</span>
              <span
                class="field-value"
                style="color: {cruxRatingColor(cruxRating('lcp', crux.lcp_p75_ms))}"
              >
                {formatCruxMs(crux.lcp_p75_ms)}
              </span>
            </div>
          {/if}
          {#if crux.inp_p75_ms != null}
            <div class="field">
              <span class="field-label">{m['detail.crux_inp']()}</span>
              <span
                class="field-value"
                style="color: {cruxRatingColor(cruxRating('inp', crux.inp_p75_ms))}"
              >
                {formatCruxMs(crux.inp_p75_ms)}
              </span>
            </div>
          {/if}
          {#if crux.cls_p75 != null}
            <div class="field">
              <span class="field-label">{m['detail.crux_cls']()}</span>
              <span
                class="field-value"
                style="color: {cruxRatingColor(cruxRating('cls', crux.cls_p75))}"
              >
                {formatCruxCls(crux.cls_p75)}
              </span>
            </div>
          {/if}
        </div>
        <p class="text-sm text-muted-foreground">
          {crux.level === 'url' ? m['detail.crux_level_url']() : m['detail.crux_level_origin']()}
          {#if crux.collection_start && crux.collection_end}
            · {m['detail.crux_window']({
              start: crux.collection_start,
              end: crux.collection_end,
            })}
          {/if}
          {#if crux.cached}
            · {m['detail.crux_cached']()}
          {/if}
        </p>
        <div class="flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={runCruxAudit}
            disabled={cruxLoading}
          >
            <RotateCw class="size-3.5" />
            {m['detail.crux_rerun']()}
          </Button>
        </div>
      {:else}
        <p class="text-sm text-muted-foreground">{m['detail.crux_empty']()}</p>
        <div>
          <Button
            variant="outline"
            size="sm"
            class="gap-1.5"
            onclick={runCruxAudit}
            disabled={cruxLoading}
          >
            <Users class="size-3.5" />
            {m['detail.crux_run']()}
          </Button>
        </div>
      {/if}
    </CardContent>
  </Card>
{/snippet}

{#snippet issuesContent()}
  <Card size="sm">
    <CardContent class="pt-4">
      <div class="issue-filter-row" role="group" aria-label={m['filter.severity']()}>
        {#each ['all', 'error', 'warning', 'info'] as const as level (level)}
          <button
            type="button"
            class={cn('issue-filter-btn', issueFilter === level && 'active')}
            aria-pressed={issueFilter === level}
            onclick={() => (issueFilter = level)}
          >
            {level === 'all'
              ? m['detail.issues.filter_all']()
              : level === 'error'
                ? m['detail.issues.filter_errors']()
                : level === 'warning'
                  ? m['detail.issues.filter_warnings']()
                  : m['detail.issues.filter_info']()}
          </button>
        {/each}
      </div>
      <div class="issue-list">
        {#each detailIssues as issue, i (i)}
          {@const params = parseIssueParams(issue.message, issue.issue_type)}
          {@const refInfo = elementReference(issue)}
          <div class="issue-card issue-{issue.severity}">
            <div class="issue-header">
              <Badge variant={severityBadgeVariant(issue.severity)}>
                {translateSeverity(issue.severity)}
              </Badge>
              <span class="issue-type">{translateIssueName(issue.issue_type)}</span>
            </div>
            <div class="issue-message">{translateIssueMessage(issue.issue_type, params)}</div>
            <div class="issue-details">
              {#if issue.element}
                <span class="issue-detail"><code>{issue.element}</code></span>
              {/if}
              {#if issue.xpath}
                <Popover>
                  <PopoverTrigger>
                    <Button
                      variant="outline"
                      size="sm"
                      class={cn(
                        'issue-detail issue-xpath copy-btn h-auto px-2.5 py-1.5',
                        copiedField === `xpath-${issue.xpath}` && 'copied'
                      )}
                      onclick={() => copyToClipboard(issue.xpath, `xpath-${issue.xpath}`)}
                    >
                      {#if copiedField === `xpath-${issue.xpath}`}
                        <Check class="size-3.5" />
                        <span class="copy-text">{m['detail.copied']()}</span>
                      {:else}
                        <Copy class="size-3.5" />
                        <span class="copy-text">{m['detail.copy_xpath']()}</span>
                      {/if}
                      <code class="copy-value">{issue.xpath}</code>
                    </Button>
                  </PopoverTrigger>
                  <PopoverContent class="w-80">
                    <div class="flex flex-col gap-2">
                      <span class="text-xs font-medium text-muted-foreground">
                        {m['detail.copy_xpath']()}
                      </span>
                      <code class="text-xs font-mono break-all">{issue.xpath}</code>
                      <Button
                        variant="outline"
                        size="sm"
                        class="w-fit"
                        onclick={() => copyToClipboard(issue.xpath, `xpath-${issue.xpath}`)}
                      >
                        {#if copiedField === `xpath-${issue.xpath}`}
                          <Check class="size-3.5" />
                          {m['detail.copied']()}
                        {:else}
                          <Copy class="size-3.5" />
                          {m['detail.copy_xpath']()}
                        {/if}
                      </Button>
                    </div>
                  </PopoverContent>
                </Popover>
              {/if}
            </div>
            {#if translateIssueFix(issue.issue_type)}
              <div class="issue-fix-block">
                <div class="issue-fix-line">
                  <span class="issue-fix-label">{m['seo.why']()}</span>
                  <span class="issue-fix-text">{translateIssueWhy(issue.issue_type)}</span>
                </div>
                <div class="issue-fix-line">
                  <span class="issue-fix-label">{m['seo.fix']()}</span>
                  <span class="issue-fix-text">{translateIssueFix(issue.issue_type)}</span>
                </div>
                {#if translateIssueExpected(issue.issue_type)}
                  <div class="issue-fix-line">
                    <span class="issue-fix-label">{m['seo.expected']()}</span>
                    <pre class="seo-expected-code"><code
                        >{translateIssueExpected(issue.issue_type)}</code
                      ></pre>
                  </div>
                {/if}
              </div>
            {/if}
            {#if refInfo}
              <button
                class="ref-toggle"
                type="button"
                onclick={() => toggleRef(i)}
                aria-expanded={expandedRef.has(i)}
              >
                <ChevronDown
                  class={cn(
                    'size-3.5 transition-transform duration-200',
                    expandedRef.has(i) && 'rotate-180'
                  )}
                />
                <span>{m['element.reference.title']()}</span>
              </button>
              {#if expandedRef.has(i)}
                <ElementReferencePanel tag={refInfo.tag} reference={refInfo.reference} />
              {/if}
            {/if}
          </div>
        {/each}
      </div>
    </CardContent>
  </Card>
{/snippet}

<style>
  .detail-layer {
    position: fixed;
    inset: 0;
    z-index: 200;
    display: flex;
    justify-content: flex-end;
  }

  .detail-backdrop {
    position: absolute;
    inset: 0;
    border: 0;
    background: var(--overlay-scrim);
    cursor: default;
  }

  .fullpage {
    position: relative;
    z-index: 1;
    width: min(1100px, calc(100vw - 48px));
    height: 100vh;
    height: 100dvh;
    background: var(--bg-deep);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: var(--shadow-inspector);
    will-change: transform, opacity;
  }

  .fullpage:focus {
    outline: none;
  }

  /* Header */
  .fullpage-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: calc(12px + var(--safe-top)) max(20px, var(--safe-right)) 12px
      max(20px, var(--safe-left));
    background: var(--bg-card);
    flex-shrink: 0;
    z-index: 10;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
    flex: 1;
  }

  .page-url {
    margin: 0;
    font-size: 0.9rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .header-right {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-shrink: 0;
  }

  .header-meta {
    font-size: 0.8rem;
    color: var(--text-muted);
    white-space: nowrap;
  }

  :global(.detail-tabs) {
    min-height: 48px;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scrollbar-width: thin;
    padding-right: max(16px, var(--safe-right));
    padding-left: max(16px, var(--safe-left));
  }

  :global(.detail-tabs [data-slot='tabs-trigger']) {
    min-height: 44px;
    flex-shrink: 0;
    white-space: nowrap;
  }

  /* Body */
  .fullpage-body {
    height: 100%;
    overflow-y: auto;
    padding: var(--panel-padding);
    padding-right: max(var(--panel-padding), var(--safe-right));
    padding-bottom: calc(var(--panel-padding) + var(--safe-bottom));
    padding-left: max(var(--panel-padding), var(--safe-left));
    overscroll-behavior: contain;
  }

  .fullpage-error {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  /* Overview */
  .overview-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr));
    gap: 24px;
    max-width: 1200px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .field-label {
    font-size: 0.72rem;
    text-transform: uppercase;
    color: var(--text-muted);
    font-weight: 600;
  }

  .field-value {
    font-size: 0.88rem;
    color: var(--text);
    word-break: break-all;
  }

  a.field-value {
    color: var(--accent);
    text-decoration: none;
  }
  a.field-value:hover {
    text-decoration: underline;
  }
  a.field-value:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
    border-radius: 2px;
  }

  .field-row {
    display: flex;
    gap: 16px;
    flex-wrap: wrap;
  }
  .field-row .field {
    flex: 1 1 0;
    min-width: 140px;
  }

  .stats-row {
    align-items: center;
  }

  .hreflang-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .extraction-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 1rem;
    font-size: 0.875rem;
  }
  .extraction-values {
    margin: 0;
    padding-left: 1.25rem;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .page-extraction-form {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    border-top: 1px solid var(--border);
    padding-top: 1rem;
  }
  .page-extraction-actions,
  .extraction-draft-grid {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
  }
  .extraction-draft-grid > :global(*) {
    flex: 1 1 8rem;
  }
  .extraction-preview {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    font-size: 0.875rem;
  }
  .test-error {
    color: var(--destructive);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }
  .extraction-name {
    font-weight: 600;
    flex-shrink: 0;
  }
  .extraction-value {
    text-align: right;
    word-break: break-all;
    color: var(--muted-foreground);
  }
  .hreflang-tag {
    font-size: 0.8rem;
    padding: 3px 10px;
    background: var(--bg-deep);
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .overview-full {
    grid-column: 1 / -1;
  }

  .pagespeed-chip {
    font-weight: 700;
    font-size: 0.85rem;
  }

  .seo-chip {
    font-weight: 700;
    font-size: 0.85rem;
  }

  .seo-head-row {
    display: flex;
    gap: 24px;
    align-items: center;
    flex-wrap: wrap;
  }

  .seo-score {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    width: 120px;
    height: 120px;
    border-radius: 9999px;
    border: 6px solid var(--seo-color);
    flex-shrink: 0;
  }

  .seo-score-value {
    font-size: 2rem;
    font-weight: 800;
    color: var(--seo-color);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .seo-score-grade {
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--text-secondary);
  }

  .seo-categories {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    gap: 14px;
    flex: 1;
    min-width: 280px;
  }

  .seo-category {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    background: var(--bg-deep);
    border-radius: 10px;
    box-shadow: var(--neu-pressed-sm);
  }

  .seo-category-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .seo-category-name {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .seo-category-score {
    font-size: 0.8rem;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .seo-category-score.seo-category-na {
    color: var(--text-muted);
    font-weight: 600;
  }

  .seo-category-meta {
    font-size: 0.68rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .seo-section-title {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text);
    margin: 0 0 8px;
  }

  .seo-fix-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .seo-fix {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    background: var(--bg-deep);
    border-radius: 10px;
    border-left: 3px solid var(--text-muted);
    box-shadow: var(--neu-pressed-sm);
  }
  .seo-fix.seo-fix-critical {
    border-left-color: var(--danger);
  }
  .seo-fix.seo-fix-important {
    border-left-color: var(--warning);
  }
  .seo-fix.seo-fix-minor {
    border-left-color: var(--info);
  }

  .seo-fix-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .seo-fix-message {
    font-size: 0.82rem;
    font-weight: 500;
    color: var(--text);
  }

  .seo-fix-guidance {
    font-size: 0.75rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .seo-areas {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .seo-area-group {
    border: 1px solid var(--border, var(--bg-deep));
    border-radius: 10px;
    overflow: hidden;
  }

  .seo-area-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px;
    background: var(--bg-deep);
  }

  .seo-area-name {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text);
  }

  .seo-area-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
  }

  .seo-area-item {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .seo-fix-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
    padding: 8px 10px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--border, var(--bg-deep));
  }

  .seo-fix-line {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .seo-fix-label {
    font-size: 0.66rem;
    text-transform: uppercase;
    font-weight: 700;
    color: var(--text-muted);
  }

  .seo-fix-text {
    font-size: 0.78rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .seo-expected-code {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 0.72rem;
    color: var(--success);
    background: var(--bg-deep);
    padding: 6px 8px;
    border-radius: 6px;
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .seo-examples {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
  }

  .seo-example {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 8px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--border, var(--bg-deep));
  }

  .seo-example-element {
    font-family: var(--font-mono);
    font-size: 0.72rem;
    color: var(--info);
  }

  .seo-example-snippet {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 0.7rem;
    color: var(--text-secondary);
    background: var(--bg-deep);
    padding: 6px 8px;
    border-radius: 6px;
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .seo-example-xpath {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.68rem;
    color: var(--purple);
    background: none;
    border: none;
    cursor: pointer;
    padding: 2px 4px;
    border-radius: 4px;
    text-align: left;
    max-width: 100%;
  }
  .seo-example-xpath:hover {
    color: var(--text);
    background: var(--bg-deep);
  }
  .seo-example-xpath code {
    font-family: var(--font-mono);
    font-size: 0.68rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .seo-ai-row {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin-top: 6px;
  }

  .seo-ai-result {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    padding: 8px 10px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--accent, var(--border));
  }

  .seo-ai-suggestion {
    font-size: 0.76rem;
    color: var(--text);
    line-height: 1.5;
    white-space: pre-wrap;
  }

  .seo-ai-html {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 0.72rem;
    color: var(--success);
    background: var(--bg-deep);
    padding: 6px 8px;
    border-radius: 6px;
    overflow-x: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .seo-ai-error {
    font-size: 0.72rem;
    color: var(--danger);
    line-height: 1.4;
    word-break: break-word;
  }

  .seo-area-message {
    font-size: 0.8rem;
    font-weight: 500;
    color: var(--text);
  }

  .seo-area-guidance {
    font-size: 0.72rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .pagespeed-row {
    display: flex;
    gap: 24px;
    align-items: center;
    flex-wrap: wrap;
  }

  .pagespeed-score {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    width: 120px;
    height: 120px;
    border-radius: 9999px;
    border: 6px solid var(--score-color);
    flex-shrink: 0;
  }

  .pagespeed-score-value {
    font-size: 2rem;
    font-weight: 800;
    color: var(--score-color);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .pagespeed-score-label {
    font-size: 0.68rem;
    text-transform: uppercase;
    color: var(--text-muted);
    font-weight: 600;
  }

  .pagespeed-metrics {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
    gap: 16px;
    flex: 1;
    min-width: 280px;
  }

  .readability-value {
    font-size: 0.8rem;
    font-weight: 600;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .og-image {
    max-width: 320px;
    border-radius: 12px;
    overflow: hidden;
    border: none;
    box-shadow: var(--neu-raised-sm);
  }

  .og-image img {
    display: block;
    width: 100%;
    height: auto;
  }

  .issue-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .issue-filter-row {
    display: flex;
    gap: 6px;
    margin-bottom: 12px;
    flex-wrap: wrap;
  }

  .issue-filter-btn {
    font-size: 0.75rem;
    font-weight: 600;
    padding: 4px 12px;
    border-radius: 9999px;
    border: 1px solid var(--border, var(--bg-deep));
    background: var(--bg-card);
    color: var(--text-secondary);
    cursor: pointer;
    transition:
      color var(--transition-fast),
      background var(--transition-fast),
      border-color var(--transition-fast);
  }
  .issue-filter-btn:hover {
    color: var(--text);
    border-color: var(--accent);
  }
  .issue-filter-btn.active {
    background: var(--accent-solid);
    border-color: var(--accent-solid);
    color: var(--accent-foreground);
  }

  .issue-card {
    padding: 12px 14px;
    background: var(--bg-deep);
    border-radius: 12px;
    border-left: 3px solid transparent;
    box-shadow: var(--neu-pressed-sm);
  }
  .issue-card.issue-error {
    border-left-color: var(--danger);
  }
  .issue-card.issue-warning {
    border-left-color: var(--warning);
  }
  .issue-card.issue-info {
    border-left-color: var(--info);
  }

  .issue-header {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 4px;
    flex-wrap: wrap;
  }

  .issue-type {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text);
    text-transform: capitalize;
  }

  .issue-message {
    font-size: 0.8rem;
    color: var(--text-secondary);
    margin-bottom: 6px;
    line-height: 1.4;
  }

  .issue-details {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 0.72rem;
    align-items: center;
  }

  .issue-fix-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 8px;
    padding: 8px 10px;
    background: var(--bg-card);
    border-radius: 8px;
    border: 1px solid var(--border, var(--bg-deep));
  }

  .issue-fix-line {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .issue-fix-label {
    font-size: 0.66rem;
    text-transform: uppercase;
    font-weight: 700;
    color: var(--text-muted);
  }

  .issue-fix-text {
    font-size: 0.78rem;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .ref-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--text-secondary);
    background: none;
    border: none;
    cursor: pointer;
    padding: 4px 6px;
    border-radius: 6px;
    transition:
      color var(--transition-fast),
      background var(--transition-fast);
  }
  .ref-toggle:hover {
    color: var(--accent);
    background: var(--bg-card);
  }

  .issue-detail {
    color: var(--text-muted);
  }
  .issue-detail code {
    font-family: var(--font-mono);
    color: var(--info);
    background: var(--bg-issue-info);
    padding: 2px 6px;
    border-radius: 3px;
    font-size: 0.72rem;
  }

  .issue-xpath {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: 0.7rem;
    max-width: 400px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .copy-btn {
    gap: 6px;
    color: var(--text-secondary);
  }
  .copy-btn:hover {
    border-color: var(--accent);
    color: var(--text);
  }
  .copy-btn.copied {
    border-color: var(--success);
    color: var(--success);
  }

  .copy-icon {
    display: inline-flex;
    flex-shrink: 0;
  }

  .copy-text {
    font-weight: 600;
    white-space: nowrap;
  }

  .copy-value {
    font-family: var(--font-mono);
    font-size: 0.68rem;
    color: var(--purple);
    max-width: 350px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    background: none;
    padding: 0;
  }

  /* ========== Responsive ========== */

  @media (max-width: 767px) {
    .detail-backdrop {
      display: none;
    }

    .fullpage {
      width: 100%;
      box-shadow: none;
    }

    .fullpage-header {
      padding: calc(10px + var(--safe-top)) max(12px, var(--safe-right)) 10px
        max(12px, var(--safe-left));
      gap: 8px;
    }

    .header-left {
      gap: 10px;
    }

    .header-right {
      gap: 8px;
    }

    .header-meta {
      display: none;
    }

    .recrawl-label {
      display: none;
    }

    .fullpage-body {
      padding: 16px max(16px, var(--safe-right)) calc(16px + var(--safe-bottom))
        max(16px, var(--safe-left));
    }

    .back-label {
      display: none;
    }

    .seo-categories,
    .pagespeed-metrics {
      min-width: 0;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 150px), 1fr));
    }

    .seo-fix,
    .seo-area-head,
    .extraction-row {
      flex-wrap: wrap;
    }

    .extraction-value {
      min-width: 0;
      text-align: left;
      overflow-wrap: anywhere;
    }

    .seo-example-xpath,
    .copy-btn {
      min-height: 44px;
    }

    .seo-example-xpath code,
    .copy-value {
      overflow: visible;
      text-overflow: clip;
      white-space: normal;
      overflow-wrap: anywhere;
    }

    .readability-value {
      white-space: normal;
    }

    .overview-grid {
      gap: 16px;
    }

    .field-row .field {
      min-width: 120px;
    }
  }
</style>
