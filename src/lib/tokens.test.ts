import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

/**
 * Contrato de tokens (UI-002).
 *
 * Cualquier `var(--x)` usado en `src/` debe estar definido en algún CSS o en
 * un `style="--x: …"` inline. Este test es la red de seguridad del sistema de
 * diseño: evita que se cuelen variables fantasma (el bug que tenía
 * `--text-primary` en la tabla de resultados).
 */

const SRC = join(process.cwd(), 'src');
const IGNORED_DIRS = new Set(['paraglide', 'node_modules', 'build', '.svelte-kit']);
const EXTENSIONS = ['.svelte', '.css', '.ts', '.js'];
// Datos configurables por el usuario y fixtures, no colores del tema de la app.
const COLOR_LITERAL_EXCEPTIONS = new Set([
  'routes/repro/+page.svelte',
  'lib/features/settings/SettingsModal.svelte',
]);
// Runtime CSS variables provided by Bits UI floating-element positioning.
// They must not be defined locally: doing so would override the library.
const EXTERNAL_TOKENS = new Set([
  'bits-popover-content-available-height',
  'bits-select-content-available-height',
]);

function walk(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    if (IGNORED_DIRS.has(entry)) continue;
    const full = join(dir, entry);
    const stat = statSync(full);
    if (stat.isDirectory()) walk(full, out);
    // Los propios tests contienen `--name:` en comentarios/ejemplos: no son
    // consumidores reales del contrato de tokens.
    else if (entry.endsWith('.test.ts')) continue;
    else if (EXTENSIONS.some((ext) => entry.endsWith(ext))) out.push(full);
  }
  return out;
}

function collect() {
  const files = walk(SRC);
  const defined = new Map<string, string[]>();
  const used = new Map<string, string[]>();

  for (const file of files) {
    const rel = relative(SRC, file).replace(/\\/g, '/');
    const source = readFileSync(file, 'utf8');

    // Definiciones: `--name:` en bloques CSS o en atributos style inline.
    for (const match of source.matchAll(/(^|[\s;{"'])--([a-zA-Z0-9-]+)\s*:/g)) {
      const name = match[2];
      if (!defined.has(name)) defined.set(name, []);
      defined.get(name)!.push(rel);
    }

    // Usos: `var(--name)` (con o sin fallback).
    for (const match of source.matchAll(/var\(\s*--([a-zA-Z0-9-]+)/g)) {
      const name = match[1];
      if (!used.has(name)) used.set(name, []);
      used.get(name)!.push(rel);
    }
  }

  return { defined, used };
}

function themeBlock(css: string, selector: string): string {
  const start = css.indexOf(selector);
  expect(start, `falta el bloque ${selector}`).toBeGreaterThanOrEqual(0);
  const open = css.indexOf('{', start);
  const close = css.indexOf('\n}', open);
  return css.slice(open, close);
}

function hexToken(block: string, name: string): string {
  const match = block.match(new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`));
  expect(match, `falta --${name} con valor hex`).not.toBeNull();
  return match![1];
}

function luminance(hex: string): number {
  const channels = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = channels.map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(fg: string, bg: string): number {
  const [hi, lo] = [luminance(fg), luminance(bg)].sort((a, b) => b - a);
  return (hi + 0.05) / (lo + 0.05);
}

describe('design tokens', () => {
  const { defined, used } = collect();

  it('no usa variables sin definir', () => {
    const missing = [...used.keys()]
      .filter((name) => !defined.has(name) && !EXTERNAL_TOKENS.has(name))
      .sort();
    const detail = missing.map((name) => `--${name} (${used.get(name)!.join(', ')})`);
    expect(detail, `Variables usadas pero no definidas:\n${detail.join('\n')}`).toEqual([]);
  });

  it('define los alias y tokens de layout/densidad', () => {
    for (const name of [
      'text-primary',
      'accent-foreground',
      'accent-solid',
      'border-strong',
      'surface-blur',
      'sidebar-width-rail',
      'sidebar-width-normal',
      'sidebar-width-wide',
      'inspector-width',
      'row-height',
      'row-height-compact',
      'header-height',
      'header-height-compact',
      'panel-padding',
      'panel-padding-compact',
    ]) {
      expect(defined.has(name), `falta --${name}`).toBe(true);
    }
  });

  it('la densidad compacta es menor que la cómoda', () => {
    const css = readFileSync(join(SRC, 'lib/tokens.css'), 'utf8');
    const value = (name: string) => {
      const match = css.match(new RegExp(`--${name}:\\s*(\\d+)px`));
      expect(match, `falta --${name}`).not.toBeNull();
      return Number(match![1]);
    };
    expect(value('row-height-compact')).toBeLessThan(value('row-height'));
    expect(value('header-height-compact')).toBeLessThan(value('header-height'));
    expect(value('panel-padding-compact')).toBeLessThan(value('panel-padding'));
  });

  it('el tema system no duplica el bloque claro (resolveTheme ya lo resuelve)', () => {
    const css = readFileSync(join(SRC, 'lib/tokens.css'), 'utf8');
    expect(css).not.toContain("[data-theme='system']");
  });

  it('mantiene zoom, safe areas, targets táctiles y reduced motion', () => {
    const viewport = readFileSync(join(SRC, 'app.html'), 'utf8');
    expect(viewport).toContain('viewport-fit=cover');
    expect(viewport).toContain('interactive-widget=resizes-content');
    expect(viewport).not.toMatch(/maximum-scale|user-scalable\s*=\s*no/);

    const tokens = readFileSync(join(SRC, 'lib/tokens.css'), 'utf8');
    for (const side of ['top', 'right', 'bottom', 'left']) {
      expect(tokens).toContain(`env(safe-area-inset-${side}, 0px)`);
    }
    expect(tokens).toContain('--touch-target: 44px');
    expect(tokens).toContain('--ease-enter:');
    expect(readFileSync(join(SRC, 'app.css'), 'utf8')).toContain(
      '@media (prefers-reduced-motion: reduce)'
    );
  });

  it('centraliza los colores del tema en tokens.css', () => {
    const offenders: string[] = [];
    for (const file of walk(SRC)) {
      const rel = relative(SRC, file).replace(/\\/g, '/');
      if (rel === 'lib/tokens.css' || COLOR_LITERAL_EXCEPTIONS.has(rel)) continue;
      const source = readFileSync(file, 'utf8');
      if (/#[\da-fA-F]{3,8}\b|\brgba?\(/.test(source)) offenders.push(rel);
    }
    expect(offenders, 'Colores definidos fuera de tokens.css').toEqual([]);
  });

  it('los pares texto/fondo cumplen contraste AA (4.5:1) en ambos temas', () => {
    const css = readFileSync(join(SRC, 'lib/tokens.css'), 'utf8');

    for (const [theme, selector] of [
      ['dark', "[data-theme='dark']"],
      ['light', "[data-theme='light']"],
    ] as const) {
      const block = themeBlock(css, selector);
      const surfaces = ['bg-deep', 'bg-card', 'bg-hover', 'bg-sidebar'] as const;
      const textRoles = ['text', 'text-secondary', 'text-muted', 'accent'] as const;

      for (const role of textRoles) {
        for (const surface of surfaces) {
          const ratio = contrast(hexToken(block, role), hexToken(block, surface));
          expect(
            ratio,
            `${theme}: --${role} sobre --${surface} = ${ratio.toFixed(2)}:1`
          ).toBeGreaterThanOrEqual(4.5);
        }
      }

      for (const role of ['text', 'accent'] as const) {
        const ratio = contrast(hexToken(block, role), hexToken(block, 'accent-subtle'));
        expect(
          ratio,
          `${theme}: --${role} sobre --accent-subtle = ${ratio.toFixed(2)}:1`
        ).toBeGreaterThanOrEqual(4.5);
      }

      for (const solid of ['accent-solid', 'accent-solid-hover'] as const) {
        const ratio = contrast('#ffffff', hexToken(block, solid));
        expect(
          ratio,
          `${theme}: blanco sobre --${solid} = ${ratio.toFixed(2)}:1`
        ).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it('mantiene contraste en estados y controles interactivos', () => {
    const css = readFileSync(join(SRC, 'lib/tokens.css'), 'utf8');

    for (const [theme, selector] of [
      ['dark', "[data-theme='dark']"],
      ['light', "[data-theme='light']"],
    ] as const) {
      const block = themeBlock(css, selector);
      for (const state of ['success', 'warning', 'danger', 'info', 'purple'] as const) {
        const ratio = contrast(hexToken(block, state), hexToken(block, `${state}-subtle`));
        expect(
          ratio,
          `${theme}: texto --${state} sobre su superficie = ${ratio.toFixed(2)}:1`
        ).toBeGreaterThanOrEqual(4.5);
      }
      for (const control of ['border', 'border-strong', 'border-focus'] as const) {
        for (const surface of [
          'bg-card',
          'bg-deep',
          'bg-hover',
          'bg-sidebar',
          'bg-input',
        ] as const) {
          const ratio = contrast(hexToken(block, control), hexToken(block, surface));
          expect(
            ratio,
            `${theme}: --${control} sobre --${surface} = ${ratio.toFixed(2)}:1`
          ).toBeGreaterThanOrEqual(3);
        }
      }
    }
  });
});
