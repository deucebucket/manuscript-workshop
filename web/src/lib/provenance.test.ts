import { describe, expect, it } from 'vitest';
import { compareByDate, cutoffOf, dateBadge, isFaulty, passesFilter, rangeOf, safeUrl, spanOf, yearsOf, type DateFilter, type Provenance } from './provenance';

const f = (o: Partial<DateFilter> = {}): DateFilter => ({ from: null, to: null, includeUndated: false, verifiedOnly: false, ...o });
const d = (s: number | null, e: number | null, extra: Provenance = {}): Provenance => ({ date_start: s, date_end: e, ...extra });

describe('dates', () => {
  it('spans', () => {
    expect(spanOf(undefined)).toBeNull();
    expect(spanOf(d(null, null))).toBeNull();
    expect(spanOf(d(1375, null))).toEqual({ start: 1375, end: 1375 });
    expect(spanOf(d(1450, 1360))).toEqual({ start: 1360, end: 1450 });
  });
  it('badges', () => {
    expect(dateBadge(d(1375, 1375))).toBe('1375');
    expect(dateBadge(d(1360, 1450))).toBe('1360–1450');
    expect(dateBadge(d(1250, 1500, { date_confidence: 'low' }))).toBe('c.1250–1500?');
    expect(dateBadge(d(-300, -200))).toBe('300 BCE–200 BCE');
    expect(dateBadge(d(null, null))).toBeNull();
    expect(yearsOf(d(1360, 1450))).toEqual({ min: 1360, max: 1450, label: '1360–1450' });
  });
  it('overlap filter', () => {
    const range = f({ from: 1360, to: 1450 });
    expect(passesFilter(d(1400, 1400), range)).toBe(true);
    expect(passesFilter(d(1300, 1360), range)).toBe(true);   // touches the edge
    expect(passesFilter(d(1450, 1600), range)).toBe(true);
    expect(passesFilter(d(1100, 1359), range)).toBe(false);
    expect(passesFilter(d(1451, 1500), range)).toBe(false);
    expect(passesFilter(d(1000, 1900), range)).toBe(true);   // spans the whole range
  });
  it('one end only is a point', () => {
    expect(rangeOf(f({ from: 1400 }))).toEqual([1400, 1400]);
    expect(passesFilter(d(1300, 1500), f({ to: 1400 }))).toBe(true);
    expect(passesFilter(d(1401, 1500), f({ to: 1400 }))).toBe(false);
    expect(rangeOf(f())).toBeNull();
  });
  it('undated and verified', () => {
    expect(passesFilter(undefined, f({ from: 1360, to: 1450 }))).toBe(false);
    expect(passesFilter(undefined, f({ from: 1360, to: 1450, includeUndated: true }))).toBe(true);
    expect(passesFilter(undefined, f())).toBe(true);
    expect(passesFilter(d(1400, 1400, { verified: false }), f({ verifiedOnly: true }))).toBe(false);
    expect(passesFilter(d(1400, 1400, { verified: true }), f({ verifiedOnly: true }))).toBe(true);
    expect(passesFilter(undefined, f({ verifiedOnly: true }))).toBe(false);
  });
  it('sort: start, end, undated last', () => {
    const xs = [undefined, d(1400, 1450), d(1300, 1500), d(1400, 1410), d(null, null)];
    const s = [...xs].sort(compareByDate).map((p) => (p ? dateBadge(p) : null));
    expect(s).toEqual(['1300–1500', '1400–1410', '1400–1450', null, null]);
  });
  it('urls', () => {
    expect(safeUrl('https://a.org/x')).toBe('https://a.org/x');
    expect(safeUrl('javascript:alert(1)')).toBeNull();
    expect(safeUrl(null)).toBeNull();
  });
});

describe('faulty tracings', () => {
  const bad = { date_start: 1400, date_end: 1400, verified: false, flags: ['trace_defect'] };
  const ok = { date_start: 1400, date_end: 1400, verified: true, flags: [] };
  it('are hidden unless asked for, with or without a date range', () => {
    const base = { from: null, to: null, includeUndated: true, verifiedOnly: false };
    expect(isFaulty(bad)).toBe(true);
    expect(isFaulty(ok)).toBe(false);
    expect(passesFilter(bad, base)).toBe(false);
    expect(passesFilter(bad, { ...base, showFaulty: true })).toBe(true);
    expect(passesFilter(ok, base)).toBe(true);
    expect(passesFilter(bad, { ...base, from: 1360, to: 1450, showFaulty: true })).toBe(true);
  });
  it('reads the cutoff answer, also from older records that name the year in the key', () => {
    expect(cutoffOf({ before_cutoff: 'yes', date_cutoff: 1300 }, null)).toEqual({ year: 1300, value: 'yes' });
    expect(cutoffOf({ before_cutoff: 'no' }, 1500)).toEqual({ year: 1500, value: 'no' });
    expect(cutoffOf({ before_cutoff: 'no' }, null)).toBeNull();
    expect(cutoffOf({ pre1200: 'yes' } as never, 1500)).toEqual({ year: 1200, value: 'yes' });
    expect(cutoffOf({}, 1500)).toEqual({ year: 1500, value: 'unknown' });
    expect(cutoffOf(null, null)).toBeNull();
  });
});
