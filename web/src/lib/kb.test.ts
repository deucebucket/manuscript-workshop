import { describe, expect, it } from 'vitest';
import { citeHref, isInterpretation } from './kb';

const base = 'https://example.org/repo/blob/main/';
describe('citeHref', () => {
  it('links tracked files at their lines', () => {
    expect(citeHref({ path: 'scripts52/REPORT 52.md', loc: 'line', start: 3, end: 9, type: 'report' }, base))
      .toBe('https://example.org/repo/blob/main/scripts52/REPORT%2052.md#L3-L9');
    expect(citeHref({ path: 'a.md', loc: 'line', start: 4, end: 4, type: 'report' }, base)).toBe(base + 'a.md#L4');
  });
  it('never links third-party sources, PDF pages, or without a base', () => {
    expect(citeHref({ path: 'ledger/sources/x.pdf', loc: 'page', start: 2, end: 2, type: 'source' }, base)).toBeNull();
    expect(citeHref({ path: 'x.html', loc: 'line', start: 2, end: 2, type: 'source', restricted: 1 }, base)).toBeNull();
    expect(citeHref({ path: 'a.md', loc: 'line', start: 1, end: 1, type: 'report' }, null)).toBeNull();
  });
});
describe('isInterpretation', () => {
  it('marks proposals and owner ideas', () => {
    expect(isInterpretation({ type: 'prior-research', label: null })).toBe(true);
    expect(isInterpretation({ type: 'owner-idea', label: null })).toBe(true);
    expect(isInterpretation({ type: 'report', label: 'proposal (disputed)' })).toBe(true);
    expect(isInterpretation({ type: 'finding', label: 'constraint K42 (finding)' })).toBe(false);
  });
});
