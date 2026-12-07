import { describe, expect, it } from 'vitest';
import { extractionValues, parseExtractionGroups } from './extraction';

describe('custom extraction result compatibility', () => {
  it('keeps every grouped value in document order', () => {
    const groups = parseExtractionGroups('{"price":["19.99","9.99"],"links":2}');
    expect(groups).toEqual([
      { name: 'price', value: ['19.99', '9.99'], values: ['19.99', '9.99'] },
      { name: 'links', value: 2, values: ['2'] },
    ]);
  });

  it('accepts legacy scalars and null', () => {
    expect(parseExtractionGroups('{"price":"19.99","missing":null}')).toEqual([
      { name: 'price', value: '19.99', values: ['19.99'] },
      { name: 'missing', value: null, values: [] },
    ]);
    expect(extractionValues(0)).toEqual(['0']);
    expect(extractionValues([])).toEqual([]);
  });

  it('ignores malformed or non-object payloads', () => {
    expect(parseExtractionGroups('broken')).toEqual([]);
    expect(parseExtractionGroups('["value"]')).toEqual([]);
    expect(parseExtractionGroups(null)).toEqual([]);
  });
});
