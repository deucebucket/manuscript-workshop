import { describe, expect, it } from 'vitest';
import { formatHash, parseHash } from './route';

describe('hash route', () => {
  it('round-trips a page', () => {
    expect(parseHash(formatHash({ m: 'a b', p: '1r' }))).toEqual({ m: 'a b', p: '1r', view: 'page', t: null });
  });
  it('names a view without a manuscript', () => {
    expect(parseHash('#/lab')).toEqual({ m: null, p: null, view: 'lab', t: null });
    expect(parseHash('#/findings/')).toEqual({ m: null, p: null, view: 'findings', t: null });
  });
  it('parses any other view by name, with a key', () => {
    expect(parseHash('#/m/s/board')).toEqual({ m: 's', p: null, view: 'board', t: null });
    expect(parseHash('#/board')).toEqual({ m: null, p: null, view: 'board', t: null });
    expect(formatHash({ m: 's', view: 'board' })).toBe('#/m/s/board');
    expect(parseHash('#/m/s/board/v2%3Aset%3Aa')).toEqual({ m: 's', p: null, view: 'board', t: 'v2:set:a' });
    expect(formatHash({ m: 's', view: 'board', t: 'v2:set:a' })).toBe('#/m/s/board/v2%3Aset%3Aa');
  });
  it('maps old view names through the aliases', () => {
    expect(parseHash('#/m/s/old-name', { 'old-name': 'findings' })).toEqual({ m: 's', p: null, view: 'findings', t: null });
    expect(parseHash('#/old-name', { 'old-name': 'findings' })).toMatchObject({ view: 'findings' });
  });
  it('never reads route parts as views', () => {
    for (const h of ['#/m/s/p', '#/m/s/chat', '#/m/s/Bad Name', '#/p', '#/filters']) expect(parseHash(h).view, h).toBe('page');
  });
  it('accepts a manuscript alone', () => {
    expect(parseHash('#/m/sample')).toEqual({ m: 'sample', p: null, view: 'page', t: null });
  });
  it('parses the findings, lab and chat views', () => {
    expect(parseHash('#/m/s/findings')).toEqual({ m: 's', p: null, view: 'findings', t: null });
    expect(parseHash(formatHash({ m: 's', view: 'board', t: 'note-21' }))).toEqual({ m: 's', p: null, view: 'board', t: 'note-21' });
    expect(parseHash('#/chat')).toEqual({ m: null, p: null, view: 'chat', t: null });
    expect(formatHash({ m: 's', view: 'findings' })).toBe('#/m/s/findings');
    expect(parseHash(formatHash({ m: 's', view: 'lab', t: 'try-1' }))).toEqual({ m: 's', p: null, view: 'lab', t: 'try-1' });
    expect(parseHash('#/m/s/lab')).toEqual({ m: 's', p: null, view: 'lab', t: null });
  });
  it('keeps up to two parts of a view key', () => {
    expect(parseHash('#/m/s/board/ch/usage')).toEqual({ m: 's', p: null, view: 'board', t: 'ch/usage' });
    expect(formatHash({ m: 's', view: 'board', t: 't165/compare' })).toBe('#/m/s/board/t165/compare');
    expect(parseHash(formatHash({ m: 's', view: 'board', t: 'cards/card a' }))).toEqual({ m: 's', p: null, view: 'board', t: 'cards/card a' });
    expect(parseHash('#/m/s/board/a/b/c').view).toBe('page');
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
  it('#/lab and #/findings are bare routes', () => {
    expect(parseHash('#/lab')).toMatchObject({ m: null, view: 'lab' });
    expect(parseHash('#/findings')).toMatchObject({ m: null, view: 'findings' });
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
