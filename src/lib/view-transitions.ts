import { flushSync } from 'svelte';
import { reducedMotion } from '#lib/responsive.svelte.ts';

/** Apply a synchronous Svelte state update inside a native view transition.
 * Falls back to the immediate update on WebViews without the API, and never
 * animates when the user has requested reduced motion. */
export function runViewTransition(update: () => void): boolean {
  if (
    reducedMotion.current ||
    typeof document === 'undefined' ||
    typeof document.startViewTransition !== 'function'
  ) {
    update();
    return false;
  }

  document.startViewTransition(() => flushSync(update));
  return true;
}
