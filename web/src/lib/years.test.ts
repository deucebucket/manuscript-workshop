import { describe, expect, it } from 'vitest';
import { parseYears, passes, yearsOfTags } from './years';

const r = (t: string) => { const y = parseYears(t); return y && [y.min, y.max]; };

describe('date parser', () => {
  it('reads years, ranges and centuries', () => {
    expect(r('1253 (seal date per the source; pre-1300: yes)')).toEqual([1253, 1253]);
    expect(r('1391-1430')).toEqual([1391, 1430]);
    expect(r('c. 150-800 CE (Elder Futhark) [before 1300: yes]')).toEqual([150, 800]);
    expect(r('c. 700 CE [before 1300: yes]')).toEqual([700, 700]);
    expect(r('c. 13th-15th c. [before 1300: yes]')).toEqual([1200, 1499]);
    expect(r('14th c.')).toEqual([1300, 1399]);
    expect(r('5th-11th c. (Anglo-Saxon futhorc) [before 1300: yes]')).toEqual([400, 1099]);
    expect(r('c. 800-1100 CE and later (Younger Futhark) [before 1300: yes]')).toEqual([800, 1100]);
    expect(r('1st c. BCE origin; common in Insular and medieval MSS to 15th c. [before 1300: yes]')).toEqual([-100, 1499]);
    expect(r('19th-c. reconstruction of an older drawing; not a dated medieval drawing [before 1300: unverified]')).toBeNull();
  });
  it('uses only the cutoff flag when the text says the date is unknown', () => {
    expect(r("undated in the source text [before 1300: unverified]")).toBeNull();
    expect(r('per-sign date not verified; block spans c. 300-1800 CE [before 1300: unverified]')).toBeNull();
    expect(r('Romanesque (style period as headed on plate; no calendar date) [pre1300: yes]')).toEqual([null, 1299]);
    expect(r('Renaissance (style period as headed on plate; no calendar date) [before 1300: no]')).toEqual([1300, null]);
    expect(r('Gothic (style period as headed on plate; no calendar date) [before 1300: unverified]')).toBeNull();
  });
  it('prefers a normalised year tag', () => {
    expect(yearsOfTags(['meaning: x', 'years: 1391-1430', 'date: 15th c.'])).toMatchObject({ min: 1391, max: 1430 });
    expect(yearsOfTags(['date: 1381'])).toMatchObject({ min: 1381, max: 1381, label: '1381' });
    expect(yearsOfTags(['meaning: x'])).toBeNull();
  });
  it('filters before / after years', () => {
    const y = (min: number | null, max: number | null) => ({ min, max, label: '' });
    expect(passes(y(1391, 1430), 1450, null, false)).toBe(true);
    expect(passes(y(1391, 1430), 1391, null, false)).toBe(false);
    expect(passes(y(null, 1449), 1450, null, false)).toBe(true);    // flagged before 1450
    expect(passes(y(null, 1449), 1391, null, false)).toBe(false);   // not known to be before 1391
    expect(passes(y(1450, null), 1450, null, false)).toBe(false);
    expect(passes(null, 1450, null, false)).toBe(false);
    expect(passes(null, 1450, null, true)).toBe(true);
    expect(passes(y(1200, 1499), 1450, 1300, false)).toBe(true);
    expect(passes(y(1200, 1250), null, 1300, false)).toBe(false);
    expect(passes(null, null, null, false)).toBe(true);
  });
});
