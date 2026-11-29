import { describe, expect, it, vi } from 'vitest';
import { buildCommands, type Actions, type AppCtx } from './appcommands';
import { Registry } from './commands';
import { extras, extraView } from './extras';
import { FALLBACK, parseFeatures } from './features';

const actions = () => new Proxy({}, { get: () => vi.fn() }) as unknown as Actions;
const ctx = (over: Partial<AppCtx> = {}): AppCtx => ({
  view: 'page', m: 'm', features: FALLBACK, pageOpen: true, canPrev: true, canNext: true, placing: false, panel: null,
  tagsOpen: false, textToolsOpen: false, chatOpen: false, hasCounts: false, findings: 0, items: 0, navShown: true,
  installable: false, theme: 'system', dark: true, hasLines: false,
  tools: { mirror: false, flipV: false, invert: false, rotation: 0, loupe: false, cone: false, measure: false, lines: false, symbols: false, aiCrop: false, itemCrop: false, transformed: false },
  ...over,
});
const reg = () => { const r = new Registry<AppCtx>(); r.register(buildCommands(actions())); return r; };
const ids = (r: Registry<AppCtx>, c: AppCtx, place?: 'top' | 'viewer' | 'views') => r.visible(c, place).map((x) => x.id);

describe('app commands follow the server features', () => {
  it('hides specialised views and the assistant on a plain server', () => {
    const v = ids(reg(), ctx(), 'views');
    expect(v).toContain('view.open.compare');
    expect(v).toContain('view.open.findings');
    for (const off of ['view.open.lab', ...extras.views.map((x) => `view.open.${x.view}`)]) expect(v).not.toContain(off);
    const all = ids(reg(), ctx());
    for (const off of ['view.show.chat', 'chat.crop', 'chat.send_view', 'tools.symbols']) expect(all).not.toContain(off);
  });
  it('shows them when the server turns them on', () => {
    const f = parseFeatures({ views: { lab: true, chat: true, board: true } });
    const all = ids(reg(), ctx({ features: f }));
    expect(all).toEqual(expect.arrayContaining(['view.show.chat', 'chat.send_view', 'tools.symbols']));
    // Views no generic screen exists for show only in a build with the extra that adds them.
    for (const v of ['lab', 'board']) expect(all.includes(`view.open.${v}`)).toBe(!!extraView(v));
  });
  it('lists an optional view only when an extra provides it', () => {
    const names = ['lab', 'board', ...extras.views.map((x) => x.view)];
    const f = parseFeatures({ views: Object.fromEntries(names.map((v) => [v, true])) });
    const v = ids(reg(), ctx({ features: f }), 'views');
    for (const view of names) expect(v.includes(`view.open.${view}`)).toBe(!!extraView(view));
  });
  it('offers line tools only on pages with positioned lines, and counts only when there are counts', () => {
    expect(ids(reg(), ctx())).not.toContain('tools.cone');
    const lined = ids(reg(), ctx({ hasLines: true }));
    expect(lined).toContain('tools.cone');
    expect(lined.includes('tools.lines')).toBe(extras.pageTools.some((t) => t.id === 'lines'));
    expect(ids(reg(), ctx(), 'top')).not.toContain('view.show.counts');
    expect(ids(reg(), ctx({ hasCounts: true }), 'top')).toContain('view.show.counts');
  });
  it('keeps the viewer toolbar to image tools, and empty without a page', () => {
    expect(ids(reg(), ctx({ pageOpen: false }), 'viewer')).toEqual([]);
    expect(ids(reg(), ctx(), 'viewer').slice(0, 3)).toEqual(['view.zoom_out', 'view.zoom_in', 'view.fit']);
    expect(ids(reg(), ctx({ tools: { ...ctx().tools, transformed: true } }), 'viewer')).toContain('view.reset');
  });
  it('maps the arrow keys to page turns and stops at the ends', () => {
    const r = reg();
    const key = (k: string) => ({ key: k, ctrlKey: false, metaKey: false, shiftKey: false, altKey: false });
    expect(r.forKey(key('ArrowRight'), ctx())?.id).toBe('page.next');
    expect(r.forKey(key('ArrowLeft'), ctx())?.id).toBe('page.prev');
    expect(r.forKey(key('ArrowRight'), ctx({ canNext: false }))).toBeNull();
    expect(r.forKey(key('ArrowRight'), ctx({ view: 'findings' }))).toBeNull();
  });
  it('has unique ids and labels free of model or project names', () => {
    const all = buildCommands(actions());
    expect(new Set(all.map((c) => c.id)).size).toBe(all.length);
    for (const c of all) expect(c.label).not.toMatch(/\d+B\b|\(R\d+\)/);
  });
});
