import { describe, expect, it } from 'vitest';
import { filterPickerSymbols, formatAutoReview, normalizeSymbolToken, type PickerSymbol } from './symbol-picker';

const sample: PickerSymbol[] = [
  { key: '1', label: 'cp', aliases: ['cp'], subtitle: 'Unified' },
  { key: '2', label: 'p', aliases: ['p'], subtitle: 'Unified' },
  { key: '3', label: 'starter.p', aliases: ['starter.p', 'p'], subtitle: 'Unified' },
  { key: '4', label: '@150;', aliases: ['at150'], subtitle: 'Hand 1' },
  { key: '5', label: 'lig_sh', aliases: ['lig_sh'], subtitle: 'Hand 2' },
];

describe('symbol-picker helpers', () => {
  it('normalizes @-codes and atNNN tokens symmetrically', () => {
    expect(normalizeSymbolToken('@150;')).toBe('at150');
    expect(normalizeSymbolToken('@150')).toBe('at150');
    expect(normalizeSymbolToken('at150')).toBe('at150');
  });

  it('ranks exact match above prefix and substring matches', () => {
    const out = filterPickerSymbols(sample, 'p');
    expect(out[0].label).toBe('p');
    expect(out.map((x) => x.label)).toContain('starter.p');
    expect(out.map((x) => x.label)).toContain('cp');
    expect(filterPickerSymbols(sample, 'sh')[0]?.key).toBe('5');
  });

  it('matches @150 when searching at150 and vice versa', () => {
    expect(filterPickerSymbols(sample, 'at150')[0]?.key).toBe('4');
    expect(filterPickerSymbols(sample, '@150')[0]?.key).toBe('4');
    expect(filterPickerSymbols(sample, '@15')[0]?.key).toBe('4');
  });

  it('suppresses raw non-actionable vlm_review placeholder dicts', () => {
    expect(formatAutoReview({ status: 'instrument failed controls; not used' })).toBeNull();
    expect(formatAutoReview({ verdict: 'clean', summary: 'good match to f2r' })).toBe('clean · good match to f2r');
    expect(formatAutoReview('Looks crisp')).toBe('Looks crisp');
    expect(formatAutoReview(null)).toBeNull();
  });
});
