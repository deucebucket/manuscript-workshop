import { describe, expect, it } from 'vitest';
import { formatHash, parseHash } from './route';

describe('hash route', () => {
  it('round-trips a page', () => {
    expect(parseHash(formatHash({ m: 'a b', p: '1r' }))).toEqual({ m: 'a b', p: '1r', view: 'page', t: null });
  });
  it('names a view without a manuscript', () => {
    expect(parseHash('#/lab')).toEqual({ m: null, p: null, view: 'lab', t: null });
    expect(parseHash('#/research/')).toEqual({ m: null, p: null, view: 'research', t: null });
  });
  it('parses the glyph rating view', () => {
    expect(parseHash('#/m/s/fonts')).toEqual({ m: 's', p: null, view: 'fonts', t: null });
    expect(parseHash('#/fonts')).toEqual({ m: null, p: null, view: 'fonts', t: null });
    expect(formatHash({ m: 's', view: 'fonts' })).toBe('#/m/s/fonts');
    expect(parseHash('#/m/s/fonts/v3%3Afam%3Ach')).toEqual({ m: 's', p: null, view: 'fonts', t: 'v3:fam:ch' });
    expect(formatHash({ m: 's', view: 'fonts', t: 'v3:fam:ch' })).toBe('#/m/s/fonts/v3%3Afam%3Ach');
  });
  it('parses the groups view', () => {
    expect(parseHash('#/m/s/groups')).toEqual({ m: 's', p: null, view: 'groups', t: null });
    expect(parseHash('#/m/s/groups/set%3Ag1')).toEqual({ m: 's', p: null, view: 'groups', t: 'set:g1' });
    expect(formatHash({ m: 's', view: 'groups', t: 'set:g1' })).toBe('#/m/s/groups/set%3Ag1');
    expect(parseHash('#/groups')).toEqual({ m: null, p: null, view: 'groups', t: null });
  });
  it('accepts a manuscript alone', () => {
    expect(parseHash('#/m/sample')).toEqual({ m: 'sample', p: null, view: 'page', t: null });
  });
  it('parses research, tests and chat views', () => {
    expect(parseHash('#/m/s/research')).toEqual({ m: 's', p: null, view: 'research', t: null });
    expect(parseHash('#/m/s/tests')).toEqual({ m: 's', p: null, view: 'tests', t: null });
    expect(parseHash(formatHash({ m: 's', view: 'tests', t: 'test-21' }))).toEqual({ m: 's', p: null, view: 'tests', t: 'test-21' });
    expect(parseHash('#/chat')).toEqual({ m: null, p: null, view: 'chat', t: null });
    expect(formatHash({ m: 's', view: 'research' })).toBe('#/m/s/research');
    expect(parseHash(formatHash({ m: 's', view: 'lab', t: 'try-1' }))).toEqual({ m: 's', p: null, view: 'lab', t: 'try-1' });
    expect(parseHash('#/m/s/lab')).toEqual({ m: 's', p: null, view: 'lab', t: null });
  });
  it('parses the atlas routes', () => {
    expect(parseHash('#/m/s/atlas')).toEqual({ m: 's', p: null, view: 'atlas', t: null });
    expect(parseHash('#/m/s/atlas/ch/usage')).toEqual({ m: 's', p: null, view: 'atlas', t: 'ch/usage' });
    expect(parseHash('#/atlas')).toEqual({ m: null, p: null, view: 'atlas', t: null });
    expect(formatHash({ m: 's', view: 'atlas', t: 't165/compare' })).toBe('#/m/s/atlas/t165/compare');
    expect(parseHash('#/m/s/atlas/a/b/c').view).toBe('page');
  });
  it('parses the explore sections', () => {
    expect(parseHash('#/m/s/explore')).toEqual({ m: 's', p: null, view: 'explore', t: null });
    expect(parseHash('#/m/s/explore/task/spot-1')).toEqual({ m: 's', p: null, view: 'explore', t: 'task/spot-1' });
    expect(parseHash(formatHash({ m: 's', view: 'explore', t: 'ideas/idea a' }))).toEqual({ m: 's', p: null, view: 'explore', t: 'ideas/idea a' });
    expect(parseHash('#/m/s/explore/a/b/c').view).toBe('page');
  });
  it('round-trips the filters view with layer and compare layer', () => {
    const h = formatHash({ m: 's', p: 'f1r', view: 'filters', l: 'clahe2.5', c: 'original' });
    expect(h).toBe('#/m/s/p/f1r/filters?l=clahe2.5&c=original');
    expect(parseHash(h)).toEqual({ m: 's', p: 'f1r', view: 'filters', t: null, l: 'clahe2.5', c: 'original' });
    expect(formatHash({ m: 's', p: 'f1r', view: 'filters' })).toBe('#/m/s/p/f1r/filters');
    expect(parseHash('#/m/s/p/f1r/filters')).toMatchObject({ view: 'filters', l: null, c: null });
  });
  it('drops layer ids that fail the grammar', () => {
    expect(parseHash('#/m/s/p/f1r/filters?l=a%2Fb&c=%3Cx%3E')).toMatchObject({ view: 'filters', l: null, c: null });
    expect(parseHash('#/m/s/p/f1r/filters?l=..')).toMatchObject({ l: null });
  });
  it('round-trips the compare view with left and right targets', () => {
    const h = formatHash({ m: 'sample-codex', view: 'compare', a: 'page:f8v', b: 'item:f3v-leaf' });
    expect(h).toBe('#/m/sample-codex/compare?a=page%3Af8v&b=item%3Af3v-leaf');
    expect(parseHash(h)).toEqual({ m: 'sample-codex', p: null, view: 'compare', t: null, a: 'page:f8v', b: 'item:f3v-leaf' });
    expect(parseHash('#/m/sample-codex/compare')).toEqual({ m: 'sample-codex', p: null, view: 'compare', t: null, a: null, b: null });
    expect(parseHash('#/compare')).toEqual({ m: null, p: null, view: 'compare', t: null });
  });
  it('treats junk as empty', () => {
    expect(parseHash('#/x/y')).toEqual({ m: null, p: null, view: 'page', t: null });
    expect(parseHash('')).toEqual({ m: null, p: null, view: 'page', t: null });
  });
});

import { pickManuscript, readLastManuscript, rememberManuscript, LAST_MS_KEY } from './route';
describe('bare routes open the last-used manuscript', () => {
  const slugs = ['other-codex', 'sample-codex'];
  it('prefers the remembered manuscript', () => {
    expect(pickManuscript(slugs, 'other-codex')).toBe('other-codex');
  });
  it('falls back to the first in the list; with none, null', () => {
    expect(pickManuscript(slugs, null)).toBe('other-codex');
    expect(pickManuscript(slugs, 'gone')).toBe('other-codex');
    expect(pickManuscript(['a', 'b'], null)).toBe('a');
    expect(pickManuscript([], 'x')).toBeNull();
  });
  it('#/lab and #/research are bare routes', () => {
    expect(parseHash('#/lab')).toMatchObject({ m: null, view: 'lab' });
    expect(parseHash('#/research')).toMatchObject({ m: null, view: 'research' });
  });
  it('storage that throws is ignored', () => {
    const bad = { getItem: () => { throw new Error('blocked'); }, setItem: () => { throw new Error('blocked'); } };
    expect(readLastManuscript(bad)).toBeNull();
    expect(() => rememberManuscript('sample-codex', bad)).not.toThrow();
    const m = new Map<string, string>();
    const ok = { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
    rememberManuscript('other-codex', ok);
    expect(m.get(LAST_MS_KEY)).toBe('other-codex');
    expect(readLastManuscript(ok)).toBe('other-codex');
  });
});
