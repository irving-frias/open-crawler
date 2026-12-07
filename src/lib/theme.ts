/** Read a color from the active theme. Palette values live only in tokens.css. */
export function cssVar(name: string, fallback = 'transparent'): string {
  if (typeof document === 'undefined') return fallback;
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

export function resolveColor(value: string | undefined): string {
  if (!value) return '';
  const match = /var\((--[\w-]+)(?:\s*,\s*([^)]+))?\)/.exec(value.trim());
  if (match) return cssVar(match[1], match[2]?.trim() || 'transparent');
  return value;
}

/** Convert CSS hex/rgb colors into the channel tuple required by WebGL. */
export function colorToRgba(color: string): [number, number, number, number] {
  const hex = /^#([\da-f]{3,8})$/i.exec(color.trim())?.[1];
  if (hex) {
    const expanded = hex.length <= 4 ? [...hex].map((channel) => channel + channel).join('') : hex;
    if (expanded.length === 6 || expanded.length === 8) {
      return [
        parseInt(expanded.slice(0, 2), 16),
        parseInt(expanded.slice(2, 4), 16),
        parseInt(expanded.slice(4, 6), 16),
        expanded.length === 8 ? parseInt(expanded.slice(6, 8), 16) : 255,
      ];
    }
  }
  const channels = color.match(/[\d.]+/g)?.map(Number);
  if (channels && channels.length >= 3) {
    return [channels[0], channels[1], channels[2], Math.round((channels[3] ?? 1) * 255)];
  }
  return [0, 0, 0, 0];
}

export function resolveTheme(saved: string): 'dark' | 'light' {
  if (saved === 'dark') return 'dark';
  if (saved === 'light') return 'light';
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

export function applyTheme(saved: string) {
  document.documentElement.setAttribute('data-theme', resolveTheme(saved));
  localStorage.setItem('theme', saved);
}

export function resolveDensity(saved: string): 'comfortable' | 'compact' {
  return saved === 'compact' ? 'compact' : 'comfortable';
}

/** Density mode (T19, 1.9): compact shrinks row paddings app-wide. */
export function applyDensity(saved: string) {
  document.documentElement.setAttribute('data-density', resolveDensity(saved));
  localStorage.setItem('density', saved);
}
