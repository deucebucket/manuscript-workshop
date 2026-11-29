import { describe, expect, it } from 'vitest';
import type { Finding } from './api';
import { groupByTag, matches } from './findings';

const f = (key: string, tags: string[], title = key): Finding => ({
  key, page: null, version: 1, author: 'agent:x', ts_ms: 0,
  data: { title, body: 'Initials are unique', source: null, tags, status: 'info', round: null, region: null },
});

describe('finding helpers', () => {
  it('groups by tag with untagged last', () => {
    const g = groupByTag([f('a', ['plants']), f('b', []), f('c', ['margin', 'plants'])]);
    expect(g.map(([t, xs]) => [t, xs.map((x) => x.key)])).toEqual([['margin', ['c']], ['plants', ['a', 'c']], ['(untagged)', ['b']]]);
  });
  it('matches every word', () => {
    expect(matches(f('note-21', ['plants']), 'INITIALS note-21')).toBe(true);
    expect(matches(f('note-21', []), 'initials zebra')).toBe(false);
    expect(matches(f('x', []), '  ')).toBe(true);
  });
});
