import { describe, expect, it } from 'vitest';
import type { Finding } from './api';
import { groupByTag, matches, numberRows } from './research';

const f = (key: string, tags: string[], title = key): Finding => ({
  key, page: null, version: 1, author: 'agent:x', ts_ms: 0,
  data: { title, body: 'Openers are unique', source: null, tags, status: 'info', round: null, region: null },
});

describe('research helpers', () => {
  it('groups by tag with untagged last', () => {
    const g = groupByTag([f('a', ['round']), f('b', []), f('c', ['idea', 'round'])]);
    expect(g.map(([t, xs]) => [t, xs.map((x) => x.key)])).toEqual([['idea', ['c']], ['round', ['a', 'c']], ['(untagged)', ['b']]]);
  });
  it('matches every word', () => {
    expect(matches(f('test-21', ['plants']), 'OPENERS test-21')).toBe(true);
    expect(matches(f('test-21', []), 'openers zebra')).toBe(false);
    expect(matches(f('x', []), '  ')).toBe(true);
  });
  it('formats numbers', () => {
    expect(numberRows({ numbers: { z: 3.14159265, n: 'ok' } })).toEqual([['z', '3.142'], ['n', 'ok']]);
  });
});
