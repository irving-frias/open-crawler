import type { TabValue } from '#lib/app.svelte.ts';

/**
 * Primary navigation structure (UI-011).
 *
 * Kept as plain data (no i18n imports) so it can be unit-tested: every
 * `TabValue` must appear exactly once across the zones. Labels live in the
 * sidebar component.
 *
 * Decision C2 (confirmed): ANALYZE holds the deep-analysis views (including
 * SEO, links and extraction); ADVANCED holds compare and scheduled crawls;
 * Export stays an action and Settings a modal.
 */
export type NavZoneId = 'crawl' | 'analyze' | 'advanced';

export interface NavZone {
  id: NavZoneId;
  tabs: readonly TabValue[];
}

export const NAV_ZONES: readonly NavZone[] = [
  { id: 'crawl', tabs: ['results'] },
  {
    id: 'analyze',
    tabs: [
      'overview',
      'dashboard',
      'site_tree',
      'duplicates',
      'keywords',
      'redirects',
      'seo',
      'links',
      'extraction',
    ],
  },
  { id: 'advanced', tabs: ['comparator', 'schedule'] },
];

/** Flattened tabs in sidebar order. */
export const NAV_TABS: readonly TabValue[] = NAV_ZONES.flatMap((zone) => zone.tabs);
