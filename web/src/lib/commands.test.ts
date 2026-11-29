import { describe, expect, it, vi } from 'vitest';
import { formatShortcut, fuzzy, matchShortcut, parseShortcut, rank, Registry, remember, type Candidate, type Command } from './commands';

const c = (id: string, label: string, keywords: string, enabled = true): Candidate => ({ id, label, keywords, enabled });
const list = (): Candidate[] => [
  c('view.mirror', 'Mirror page', 'flip reverse'),
  c('page.next', 'Next page', 'forward turn'),
  c('page.prev', 'Previous page', 'back'),
  c('theme.toggle', 'Switch light and dark', 'theme mode'),
  c('view.zoom_in', 'Zoom in', 'bigger magnify'),
  c('layout.reading', 'Reading layout', 'workspace'),
];
const top = (q: string, recent: string[] = []) => { const l = list(); return l[rank(l, q, recent)[0]].id; };

// The same cases as the native palette tests: both clients rank alike.
describe('fuzzy ranking (mirrors the native palette)', () => {
  it('matches subsequences only', () => {
    expect(fuzzy('nxp', 'Next page')).not.toBeNull();
    expect(fuzzy('pxn', 'Next page')).toBeNull();
    expect(fuzzy('', 'anything')).toBe(0);
    expect(fuzzy('NEXT', 'next page')).not.toBeNull();
  });
  it('ranks word starts and prefixes higher', () => {
    expect(fuzzy('np', 'Next page')!).toBeGreaterThan(fuzzy('np', 'Unpinned')!);
    expect(fuzzy('zoom', 'Zoom in')!).toBeGreaterThan(fuzzy('zoom', 'Reset the zoom')!);
    expect(top('next')).toBe('page.next');
    expect(top('nxt')).toBe('page.next');
    expect(top('mir')).toBe('view.mirror');
  });
  it('matches keywords and ids', () => {
    expect(top('flip')).toBe('view.mirror');
    expect(top('theme.t')).toBe('theme.toggle');
    expect(top('dark')).toBe('theme.toggle');
    expect(top('workspace')).toBe('layout.reading');
  });
  it('lists recently used first', () => {
    const l = list();
    const order = rank(l, '', ['view.zoom_in', 'page.prev']);
    expect([l[order[0]].id, l[order[1]].id]).toEqual(['view.zoom_in', 'page.prev']);
    expect(order.length).toBe(l.length);
    expect(top('page', ['page.prev'])).toBe('page.prev');
  });
  it('sinks disabled entries', () => {
    const l = list();
    l[1].enabled = false;
    expect(l[rank(l, 'next', [])[0]].id).toBe('page.next');
    const order = rank(l, 'page', []);
    expect(l[order[order.length - 1]].id).toBe('page.next');
  });
  it('remembers most recent first', () => {
    let r: string[] = [];
    for (const id of ['a', 'b', 'a', 'c']) r = remember(r, id, 2);
    expect(r).toEqual(['c', 'a']);
  });
});

describe('shortcuts', () => {
  const ev = (key: string, o: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) =>
    ({ key, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...o });
  it('parses and matches', () => {
    expect(parseShortcut('Mod+Shift+P')).toEqual({ key: 'P', mod: true, shift: true, alt: false });
    expect(matchShortcut(parseShortcut('Mod+K'), ev('k', { ctrlKey: true }))).toBe(true);
    expect(matchShortcut(parseShortcut('Mod+K'), ev('k', { metaKey: true }))).toBe(true);
    expect(matchShortcut(parseShortcut('Mod+K'), ev('k'))).toBe(false);
    expect(matchShortcut(parseShortcut('Mod+Shift+P'), ev('P', { ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(matchShortcut(parseShortcut('Mod+Shift+P'), ev('p', { ctrlKey: true }))).toBe(false);
    expect(matchShortcut(parseShortcut('ArrowRight'), ev('ArrowRight'))).toBe(true);
    expect(matchShortcut(parseShortcut('ArrowRight'), ev('ArrowRight', { shiftKey: true }))).toBe(false);
    expect(matchShortcut(parseShortcut('?'), ev('?', { shiftKey: true }))).toBe(true);
    expect(matchShortcut(parseShortcut('Plus'), ev('+', { shiftKey: true }))).toBe(true);
  });
  it('formats for people', () => {
    expect(formatShortcut('Mod+K')).toBe('Ctrl+K');
    expect(formatShortcut('Mod+K', true)).toBe('⌘K');
    expect(formatShortcut('ArrowLeft')).toBe('←');
  });
});

describe('registry', () => {
  type Ctx = { page: boolean; first: boolean };
  const make = (run = vi.fn()): Command<Ctx>[] => [
    { id: 'page.next', label: 'Next page', icon: 'caret-right', group: 'Page', shortcuts: ['ArrowRight'], places: ['top'], when: (x) => x.page, run },
    { id: 'page.prev', label: 'Previous page', icon: 'caret-left', group: 'Page', shortcuts: ['ArrowLeft'], places: ['top'], when: (x) => x.page, enabled: (x) => !x.first, run },
    { id: 'palette.open', label: 'Command palette', icon: 'command', group: 'Help', shortcuts: ['Mod+K', 'Mod+Shift+P'], run },
  ];
  it('filters by context and place', () => {
    const r = new Registry<Ctx>();
    r.register(make());
    expect(r.visible({ page: false, first: false }).map((x) => x.id)).toEqual(['palette.open']);
    expect(r.visible({ page: true, first: false }, 'top').map((x) => x.id)).toEqual(['page.next', 'page.prev']);
  });
  it('registers once per id (a later registration replaces)', () => {
    const r = new Registry<Ctx>();
    r.register(make());
    r.register([{ ...make()[0], label: 'Forward' }]);
    expect(r.all().length).toBe(3);
    expect(r.get('page.next')?.label).toBe('Forward');
  });
  it('runs only enabled commands', () => {
    const run = vi.fn();
    const r = new Registry<Ctx>();
    r.register(make(run));
    expect(r.run('page.prev', { page: true, first: true })).toBe(false);
    expect(r.run('page.prev', { page: true, first: false })).toBe(true);
    expect(run).toHaveBeenCalledTimes(1);
  });
  it('maps keys, ignoring plain keys while typing', () => {
    const r = new Registry<Ctx>();
    r.register(make());
    const ctx = { page: true, first: false };
    const key = { key: 'ArrowRight', ctrlKey: false, metaKey: false, shiftKey: false, altKey: false };
    expect(r.forKey(key, ctx)?.id).toBe('page.next');
    const field = { closest: (s: string) => (s.includes('input') ? {} : null) };
    expect(r.forKey({ ...key, target: field as unknown as EventTarget }, ctx)).toBeNull();
    expect(r.forKey({ ...key, key: 'k', ctrlKey: true, target: field as unknown as EventTarget }, ctx)?.id).toBe('palette.open');
  });
});
