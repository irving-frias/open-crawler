import { MediaQuery } from 'svelte/reactivity';

/** Layout follows available space; Android is only relevant to window APIs. */
export const phone = new MediaQuery('(max-width: 767px)');
export const tablet = new MediaQuery('(min-width: 768px) and (max-width: 1023px)');
export const desktop = new MediaQuery('(min-width: 1024px)');
export const coarsePointer = new MediaQuery('(pointer: coarse)');
export const reducedMotion = new MediaQuery('(prefers-reduced-motion: reduce)');

export const isAndroid = typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent);

export function motionBehavior(): ScrollBehavior {
  return reducedMotion.current ? 'auto' : 'smooth';
}
