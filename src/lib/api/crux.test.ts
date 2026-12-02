import { describe, expect, it } from 'vitest';
import { cruxRating, formatCruxCls, formatCruxMs } from './crux';

describe('cruxRating', () => {
  it('rates LCP on the CWV thresholds', () => {
    expect(cruxRating('lcp', 2500)).toBe('good');
    expect(cruxRating('lcp', 2501)).toBe('needs-improvement');
    expect(cruxRating('lcp', 4000)).toBe('needs-improvement');
    expect(cruxRating('lcp', 4001)).toBe('poor');
  });

  it('rates INP on the CWV thresholds', () => {
    expect(cruxRating('inp', 200)).toBe('good');
    expect(cruxRating('inp', 500)).toBe('needs-improvement');
    expect(cruxRating('inp', 501)).toBe('poor');
  });

  it('rates CLS on the CWV thresholds', () => {
    expect(cruxRating('cls', 0.1)).toBe('good');
    expect(cruxRating('cls', 0.25)).toBe('needs-improvement');
    expect(cruxRating('cls', 0.26)).toBe('poor');
  });

  it('returns null without a p75', () => {
    expect(cruxRating('lcp', null)).toBeNull();
    expect(cruxRating('cls', undefined)).toBeNull();
  });
});

describe('formatCruxMs / formatCruxCls', () => {
  it('formats milliseconds like the PageSpeed display values', () => {
    expect(formatCruxMs(2214)).toBe('2.2 s');
    expect(formatCruxMs(183)).toBe('183 ms');
    expect(formatCruxMs(null)).toBeNull();
  });

  it('formats CLS with two decimals', () => {
    expect(formatCruxCls(0.04)).toBe('0.04');
    expect(formatCruxCls(null)).toBeNull();
  });
});
