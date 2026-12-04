import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';

const source = readFileSync(new URL('./responsive.svelte.ts', import.meta.url), 'utf8');

describe('responsive breakpoints', () => {
  it('uses MediaQuery with contiguous phone, tablet and desktop breakpoints', () => {
    expect(source).toContain("new MediaQuery('(max-width: 767px)')");
    expect(source).toContain("new MediaQuery('(min-width: 768px) and (max-width: 1023px)')");
    expect(source).toContain("new MediaQuery('(min-width: 1024px)')");
  });

  it('observes input modality and motion preference instead of device-only layout', () => {
    expect(source).toContain("new MediaQuery('(pointer: coarse)')");
    expect(source).toContain("new MediaQuery('(prefers-reduced-motion: reduce)')");
    expect(source).toContain("reducedMotion.current ? 'auto' : 'smooth'");
  });
});
