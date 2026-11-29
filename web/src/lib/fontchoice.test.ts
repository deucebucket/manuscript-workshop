import { describe, expect, it } from 'vitest';
import { captionFor, fontOptions, loadChoice, pickVariant, saveChoice, variantLabel, type FontVariant } from './fontchoice';

const v = (variant: string, label: string | null = null, family: string | null = null): FontVariant =>
  ({ variant, label, family, hand: null, sha256: 'ab'.repeat(32), bytes: 1, media_type: 'font/ttf' });

describe('font choice', () => {
  const vs = [v('hand_2', 'v3 Hand 2'), v('v2', 'v2 (older)'), v('default', 'Sample font v3 (rc1)'), v('hand_10', 'v3 Hand 10'), v('hand_1', 'v3 Hand 1')];
  it('lists the default first and hands in numeric order', () => {
    expect(fontOptions(vs).map((o) => o.label)).toEqual(['Sample font v3 (rc1)', 'v2 (older)', 'v3 Hand 1', 'v3 Hand 2', 'v3 Hand 10']);
  });
  it('names a font from its record', () => {
    expect(variantLabel(v('x', ' Label '))).toBe('Label');
    expect(variantLabel(v('x', null, 'Fam'))).toBe('Fam');
    expect(variantLabel(v('default'))).toBe('Manuscript font');
  });
  it('uses the saved choice only while it exists; otherwise the default', () => {
    expect(pickVariant(vs, 'v2')?.variant).toBe('v2');
    expect(pickVariant(vs, 'gone')?.variant).toBe('default');
    expect(pickVariant(vs, null)?.variant).toBe('default');
    expect(pickVariant([v('hand_1')], null)?.variant).toBe('hand_1');
    expect(pickVariant([], null)).toBeNull();
  });
  it('rewrites only the font part of the caption', () => {
    const cap = 'Reading A (first edition), in Sample glyphs (draft font)';
    expect(captionFor(cap, 'Sample font v3 (rc1)')).toBe('Reading A (first edition), in Sample font v3 (rc1)');
    expect(captionFor(cap, null)).toBe(cap);
    expect(captionFor('Plain reading', 'X')).toBe('Plain reading');
    expect(captionFor('Reading A, in Sample glyphs', 'v2 (older)')).toBe('Reading A, in v2 (older)');
  });
  it('storage failures are harmless', () => {
    expect(loadChoice('m')).toBeNull();   // no localStorage in the test environment
    expect(() => saveChoice('m', 'v2')).not.toThrow();
  });
});
