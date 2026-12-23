import { describe, expect, it } from 'vitest';
import { NAV_TABS, NAV_ZONES } from './nav';
import { TAB_IDS } from './tabs';

describe('primary navigation (UI-011)', () => {
  it('reaches every tab exactly once', () => {
    expect([...NAV_TABS].sort()).toEqual([...TAB_IDS].sort());
    expect(new Set(NAV_TABS).size).toBe(NAV_TABS.length);
  });

  it('keeps the three approved zones in order', () => {
    expect(NAV_ZONES.map((zone) => zone.id)).toEqual(['crawl', 'analyze', 'advanced']);
  });

  it('puts the deep-analysis views in ANALYZE and compare/schedule in ADVANCED', () => {
    const zone = (id: string) => NAV_ZONES.find((z) => z.id === id)!.tabs;
    expect(zone('analyze')).toEqual([
      'overview',
      'dashboard',
      'site_tree',
      'duplicates',
      'keywords',
      'redirects',
      'seo',
      'links',
      'extraction',
    ]);
    expect(zone('advanced')).toEqual(['comparator', 'schedule']);
  });
});
