import { cssVar } from '#lib/theme.js';

export interface ChartTheme {
  text: string;
  textSecondary: string;
  textMuted: string;
  grid: string;
  accent: string;
  tooltipBg: string;
  tooltipBorder: string;
}

export function getChartTheme(): ChartTheme {
  return {
    text: cssVar('--text'),
    textSecondary: cssVar('--text-secondary'),
    textMuted: cssVar('--text-muted'),
    grid: cssVar('--chart-grid'),
    accent: cssVar('--accent'),
    tooltipBg: cssVar('--bg-card'),
    tooltipBorder: cssVar('--border'),
  };
}

export { resolveColor } from '#lib/theme.js';

export function fontFamily(): string {
  return (
    getComputedStyle(document.body).fontFamily || '-apple-system, BlinkMacSystemFont, sans-serif'
  );
}

export function watchTheme(callback: () => void): () => void {
  const observer = new MutationObserver(() => callback());
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme', 'class'],
  });
  return () => observer.disconnect();
}
