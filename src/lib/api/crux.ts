import { invoke } from '@tauri-apps/api/core';
import type { CruxRecord } from './types';

export type { CruxRecord };

export function getCruxRecord(projectId: string, url: string): Promise<CruxRecord> {
  return invoke<CruxRecord>('get_crux_record', { projectId, url });
}

export type CruxRating = 'good' | 'needs-improvement' | 'poor';

/** Core Web Vitals thresholds on the p75 (the value Google scores). */
export function cruxRating(
  metric: 'lcp' | 'inp' | 'cls',
  p75: number | null | undefined
): CruxRating | null {
  if (p75 == null) return null;
  if (metric === 'lcp') return p75 <= 2500 ? 'good' : p75 <= 4000 ? 'needs-improvement' : 'poor';
  if (metric === 'inp') return p75 <= 200 ? 'good' : p75 <= 500 ? 'needs-improvement' : 'poor';
  return p75 <= 0.1 ? 'good' : p75 <= 0.25 ? 'needs-improvement' : 'poor';
}

export function cruxRatingColor(rating: CruxRating | null): string {
  if (rating === 'good') return 'var(--success)';
  if (rating === 'needs-improvement') return 'var(--warning)';
  if (rating === 'poor') return 'var(--destructive)';
  return 'var(--muted-foreground)';
}

/** Milliseconds as "2.2 s" or "183 ms", mirroring the PageSpeed display values. */
export function formatCruxMs(ms: number | null | undefined): string | null {
  if (ms == null) return null;
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${ms} ms`;
}

export function formatCruxCls(cls: number | null | undefined): string | null {
  if (cls == null) return null;
  return cls.toFixed(2);
}
