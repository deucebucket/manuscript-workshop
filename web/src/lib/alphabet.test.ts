import { describe, expect, it } from 'vitest';
import { alphabetName, isAlphabetLayer, isAlphabetVariant, sortAlphabets } from './alphabet';
import { fontOptions, pickVariant, type FontVariant } from './fontchoice';

const v = (variant: string): FontVariant => ({ variant, label: null, family: null, hand: null, sha256: 'ab'.repeat(32), bytes: 1, media_type: 'font/ttf' });

describe('alphabets', () => {
  it('tells alphabet layers and fonts apart from the rest', () => {
    expect(isAlphabetLayer({ layer: 'alpha_runic' })).toBe(true);
    expect(isAlphabetLayer({ layer: 'diplomatic' })).toBe(false);
    expect(isAlphabetVariant(v('alpha_greek'))).toBe(true);
    expect(isAlphabetVariant(v('hand_1'))).toBe(false);
  });
  it('names and orders them', () => {
    expect(alphabetName('Alphabet: Runic (after Smith), 1976')).toBe('Runic (after Smith), 1976');
    const ls = [{ layer: 'alpha_runic' }, { layer: 'alpha_latin' }, { layer: 'alpha_greek' }];
    expect(sortAlphabets(ls, ['latin', 'runic']).map((l) => l.layer)).toEqual(['alpha_latin', 'alpha_runic', 'alpha_greek']);
    expect(sortAlphabets(ls, []).map((l) => l.layer)).toEqual(['alpha_greek', 'alpha_latin', 'alpha_runic']);
  });
  it('keeps alphabet fonts out of the scribe font picker and its default', () => {
    const vs = [v('alpha_latin'), v('default'), v('hand_1')];
    expect(fontOptions(vs).map((o) => o.id)).toEqual(['default', 'hand_1']);
    expect(pickVariant(vs, 'alpha_latin')?.variant).toBe('default');
    expect(pickVariant([v('alpha_latin'), v('hand_2')], null)?.variant).toBe('hand_2');
  });
});
