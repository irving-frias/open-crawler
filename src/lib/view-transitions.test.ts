import { afterEach, describe, expect, it, vi } from 'vitest';
import { runViewTransition } from './view-transitions.ts';

vi.mock('svelte', () => ({ flushSync: (update: () => void) => update() }));

afterEach(() => vi.unstubAllGlobals());

describe('runViewTransition', () => {
  it('falls back to an immediate update when the API is unavailable', () => {
    vi.stubGlobal('document', {});
    const update = vi.fn();
    expect(runViewTransition(update)).toBe(false);
    expect(update).toHaveBeenCalledOnce();
  });

  it('uses the native API when supported', () => {
    const startViewTransition = vi.fn((update: () => void) => update());
    vi.stubGlobal('document', { startViewTransition });
    const update = vi.fn();
    expect(runViewTransition(update)).toBe(true);
    expect(startViewTransition).toHaveBeenCalledOnce();
    expect(update).toHaveBeenCalledOnce();
  });
});
