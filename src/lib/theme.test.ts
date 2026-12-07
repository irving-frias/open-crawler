import { describe, expect, it } from 'vitest';
import { colorToRgba, resolveColor } from '#lib/theme.js';

describe('theme color utilities', () => {
  it('converts theme colors to WebGL channels', () => {
    expect(colorToRgba('#5eead4')).toEqual([94, 234, 212, 255]);
    expect(colorToRgba('#0f766e80')).toEqual([15, 118, 110, 128]);
    expect(colorToRgba('#fff')).toEqual([255, 255, 255, 255]);
    expect(colorToRgba('rgb(15, 118, 110)')).toEqual([15, 118, 110, 255]);
    expect(colorToRgba('rgba(15, 118, 110, 0.5)')).toEqual([15, 118, 110, 128]);
  });

  it('uses a neutral transparent fallback for unknown colors', () => {
    expect(colorToRgba('')).toEqual([0, 0, 0, 0]);
    expect(colorToRgba('not-a-color')).toEqual([0, 0, 0, 0]);
    expect(resolveColor(undefined)).toBe('');
  });
});
