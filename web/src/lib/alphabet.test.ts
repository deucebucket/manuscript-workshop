import { describe, expect, it } from 'vitest';
import { alphabetName, isAlphabetLayer, isAlphabetVariant, sortAlphabets } from './alphabet';
import { fontOptions, pickVariant, type FontVariant } from './fontchoice';

const v = (variant: string): FontVariant => ({ variant, label: null, family: null, hand: null, sha256: 'ab'.repeat(32), bytes: 1, media_type: 'font/ttf' });

describe('alphabets', () => {
  it('tells alphabet layers and fonts apart from the rest', () => {
    expect(isAlphabetLayer({ layer: 'alpha_c' })).toBe(true);
    expect(isAlphabetLayer({ layer: 'text' })).toBe(false);
    expect(isAlphabetVariant(v('alpha_b'))).toBe(true);
    expect(isAlphabetVariant(v('hand_1'))).toBe(false);
  });
  it('names and orders them by label', () => {
    expect(alphabetName('Alphabet: Sample (with notes), 1976')).toBe('Sample (with notes), 1976');
    expect(sortAlphabets([{ layer: 'alpha_c' }, { layer: 'alpha_a' }, { layer: 'alpha_b' }]).map((l) => l.layer))
      .toEqual(['alpha_a', 'alpha_b', 'alpha_c']);
  });
  it('keeps alphabet fonts out of the scribe font picker and its default', () => {
    const vs = [v('alpha_a'), v('default'), v('hand_1')];
    expect(fontOptions(vs).map((o) => o.id)).toEqual(['default', 'hand_1']);
    expect(pickVariant(vs, 'alpha_a')?.variant).toBe('default');
    expect(pickVariant([v('alpha_a'), v('hand_2')], null)?.variant).toBe('hand_2');
  });
});
