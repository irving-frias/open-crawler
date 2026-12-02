import { afterEach, describe, expect, it } from 'vitest';
import { setLocale } from '#lib/paraglide/runtime.js';
import { localizeWorklistIssues } from './report';
import type { SeoIssueCount } from './types';

afterEach(async () => {
  await setLocale('en');
});

function issue(partial: Partial<SeoIssueCount>): SeoIssueCount {
  return {
    id: 'img_dimensions',
    category: 'performance',
    severity: 'warning',
    occurrences: 3,
    impact_score: 6,
    message: 'Images with explicit dimensions: 3/10',
    guidance: 'Add width and height to every image.',
    evidence: null,
    examples: [],
    ...partial,
  };
}

describe('localizeWorklistIssues', () => {
  it('localizes the work list to Spanish when the app language is es', async () => {
    await setLocale('es');
    const [out] = localizeWorklistIssues([issue({})]);
    expect(out.id).toBe('img_dimensions');
    expect(out.message).toBe('Imágenes con dimensiones explícitas: 3/10');
    expect(out.guidance).toBe(
      'Especifica width/height en las imágenes para evitar saltos de layout.'
    );
  });

  it('keeps the English text when the app language is en', async () => {
    await setLocale('en');
    const [out] = localizeWorklistIssues([issue({})]);
    expect(out.message).toBe('Images with explicit dimensions: 3/10');
  });

  it('falls back to the stored text for checks without a translation', async () => {
    await setLocale('es');
    const [out] = localizeWorklistIssues([
      issue({ id: 'unknown_check_xyz', message: 'Something in English', guidance: 'Fix it.' }),
    ]);
    expect(out.message).toBe('Something in English');
    expect(out.guidance).toBe('Fix it.');
  });
});
