import { describe, expect, it } from 'vitest';
import { flagLabel, isLow, lowCount, segments } from './glyphs';

describe('glyph confidence', () => {
  const line = { text: 'ch o', glyphs: [{ t: 'ch', conf: 0.95 }, { t: ' ' }, { t: 'o', conf: 0.4 }] };
  it('marks units under the cut', () => {
    const s = segments(line);
    expect(s.map((x) => x.low)).toEqual([false, false, true]);
    expect(s[2].title).toContain('40%');
    expect(s[1].title).toBeNull();
    expect(lowCount(line)).toBe(1);
  });
  it('falls back to plain text when glyphs are missing or do not spell the line', () => {
    expect(segments({ text: 'abc' })).toEqual([{ t: 'abc', conf: null, low: false, title: null }]);
    expect(segments({ text: 'abc', glyphs: [{ t: 'x', conf: 0.1 }] }).length).toBe(1);
  });
  it('treats a missing confidence as not low', () => {
    expect(isLow(undefined)).toBe(false);
    expect(isLow(0.69)).toBe(true);
    expect(isLow(0.7)).toBe(false);
  });
  it('names known flags and passes unknown ones through', () => {
    expect(flagLabel('seen-in-training')).toMatch(/not an independent/);
    expect(flagLabel('custom')).toBe('custom');
  });
});

import { glyphFlagClass as gfc, segments as segs2 } from './glyphs';
describe('per-glyph flags', () => {
  it('are kept on segments, named in the title, and mapped to a class', () => {
    const s = segs2({ text: 'ok', glyphs: [{ t: 'o', conf: 0.9, f: ['missed'] }, { t: 'k' }] });
    expect(s[0].flags).toEqual(['missed']);
    expect(s[0].title).toContain('possibly missed');
    expect(s[1].flags).toBeUndefined();
    expect(gfc(['strong'])).toBe('g-missed');
    expect(gfc(['excess'])).toBe('g-noink');
    expect(gfc(['disagrees-all', 'low'])).toBe('g-disagree');
    expect(gfc(['low'])).toBeNull();
    expect(gfc(undefined)).toBeNull();
  });
});
