import { describe, expect, it } from 'vitest';
import type { CountsExport } from './api';
import { fieldId, nextUncounted, parseCount, parseGroup, parseLegend, parseSequence } from './counts';

const row = (page: string, missing: string[]) => ({ page, label: page, counts: {}, missing });
const exp = (rows: ReturnType<typeof row>[]): CountsExport =>
  ({ manuscript: 'm', fields: ['a'], pages_total: rows.length, pages_counted: 0, pages: rows });

describe('nextUncounted', () => {
  const e = exp([row('p1', []), row('p2', ['a']), row('p3', []), row('p4', ['a'])]);
  it('finds the next page with a missing field', () => expect(nextUncounted(e, 'p2')).toBe('p4'));
  it('wraps around', () => expect(nextUncounted(e, 'p4')).toBe('p2'));
  it('starts from the top for an unknown page', () => expect(nextUncounted(e, null)).toBe('p2'));
  it('is null when everything is counted', () => expect(nextUncounted(exp([row('p1', [])]), 'p1')).toBeNull());
});

describe('parseCount', () => {
  it('parses whole numbers and clears on empty', () => {
    expect(parseCount(' 12 ')).toBe(12);
    expect(parseCount('')).toBeNull();
  });
  it('rejects junk', () => {
    for (const t of ['-1', '1.5', 'x', '12345678']) expect(parseCount(t)).toBeUndefined();
  });
});

describe('field helpers', () => {
  it('makes unique ids', () => {
    expect(fieldId('Root stems!', [])).toBe('root_stems');
    expect(fieldId('Root stems', ['root_stems'])).toBe('root_stems_2');
    expect(fieldId('???', [])).toBe('field');
  });
  it('parses groups, sequences and legends', () => {
    expect(parseGroup('Counts › Roots')).toEqual(['Counts', 'Roots']);
    expect(parseSequence('y,g y;  g')).toEqual(['y', 'g', 'y', 'g']);
    expect(parseLegend('y=yellow, g: green')).toEqual({ y: 'yellow', g: 'green' });
  });
});
