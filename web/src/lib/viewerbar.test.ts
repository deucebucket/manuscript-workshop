import { describe, expect, it, vi } from 'vitest';
import { buildCommands, type Actions, type AppCtx } from './appcommands';
import { Registry } from './commands';
import { FALLBACK, parseFeatures } from './features';
import { BAR_ITEMS, barItems, clampBar, defaultBarPos, FILTER_PRESETS, measure, otherLayers, presetEntries, parsePrefs } from './viewerbar';

const actions = () => new Proxy({}, { get: () => vi.fn() }) as unknown as Actions;
const ctx = (over: Partial<AppCtx> = {}): AppCtx => ({
  view: 'page', m: 'm', features: FALLBACK, pageOpen: true, canPrev: true, canNext: true, placing: false, panel: null,
  tagsOpen: false, textToolsOpen: false, chatOpen: false, hasCounts: false, findings: 0, items: 0, navShown: true,
  installable: false, theme: 'system', dark: true, hasLines: false,
  tools: { mirror: false, flipV: false, invert: false, rotation: 0, loupe: false, cone: false, measure: false, lines: false, symbols: false, aiCrop: false, itemCrop: false, transformed: true },
  ...over,
});
const reg = () => { const r = new Registry<AppCtx>(); r.register(buildCommands(actions())); return r; };
const ids = (c: AppCtx) => { const r = reg(); return barItems(c, (id) => r.get(id)).map((i) => i.id); };

describe('viewer toolbar spec', () => {
  it('registers every command id the spec names (filter is the picker, not a command)', () => {
    const r = reg();
    for (const it of BAR_ITEMS) if (it.kind !== 'filter') expect(r.get(it.id), it.id).toBeTruthy();
  });
  it('shows the spec items in spec order, filtered by each command when()', () => {
    const r = reg();
    const c = ctx({ hasLines: true, features: parseFeatures({ views: { chat: true, lab: true } }) });
    const want = BAR_ITEMS.filter((i) => i.kind === 'filter' || (r.get(i.id)!.when?.(c) ?? true)).map((i) => i.id);
    const got = ids(c);
    // every shown id keeps spec order and is a subset of the when()-passing ones
    expect(got.filter((g) => want.includes(g))).toEqual(got);
    expect(got).toEqual(BAR_ITEMS.map((i) => i.id).filter((i) => got.includes(i)));
    expect(got).toContain('chat.send_view');
    expect(got).toContain('tools.cone');
  });
  it('hides line items without positioned lines and assistant items without an assistant', () => {
    const g = ids(ctx());
    for (const off of ['tools.cone', 'tools.lines', 'chat.crop', 'chat.send_view']) expect(g).not.toContain(off);
    expect(g).toEqual(expect.arrayContaining(['view.loupe', 'filter', 'tools.measure', 'items.crop', 'view.rotate_reset', 'view.reset']));
  });
  it('hides Reset until something is changed, and everything without a page', () => {
    expect(ids(ctx({ tools: { ...ctx().tools, transformed: false } }))).not.toContain('view.reset');
    expect(ids(ctx({ pageOpen: false }))).toEqual([]);
  });
  it('lists the presets with one recommended', () => {
    expect(FILTER_PRESETS.filter((p) => p.recommended).length).toBe(1);
    expect(FILTER_PRESETS.map((p) => p.id)).toEqual(['manuscript-ink', 'clahe-2-5']);
  });
});

describe('measure', () => {
  it('gives length in px and % of width', () => {
    const m = measure({ x: 0, y: 0 }, { x: 300, y: 400 }, 1000);
    expect(m.px).toBeCloseTo(500); expect(m.pctWidth).toBeCloseTo(50);
  });
  it('measures angle from horizontal, counter-clockwise positive', () => {
    expect(measure({ x: 0, y: 0 }, { x: 10, y: 0 }, 100).deg).toBe(0);
    expect(measure({ x: 0, y: 0 }, { x: 10, y: -10 }, 100).deg).toBeCloseTo(45);   // up on screen
    expect(measure({ x: 0, y: 0 }, { x: 0, y: -10 }, 100).deg).toBeCloseTo(90);
    expect(measure({ x: 0, y: 0 }, { x: -10, y: 0 }, 100).deg).toBeCloseTo(180);
    expect(measure({ x: 0, y: 0 }, { x: 10, y: 10 }, 100).deg).toBeCloseTo(-45);
  });
  it('is safe for a zero-width image and a zero-length line', () => {
    expect(measure({ x: 1, y: 1 }, { x: 1, y: 1 }, 0)).toEqual({ px: 0, pctWidth: 0, deg: 0 });
  });
});

describe('bar position', () => {
  const bar = { w: 300, h: 40 }, area = { w: 800, h: 600 };
  it('keeps the bar inside the area', () => {
    expect(clampBar({ x: -50, y: -9 }, bar, area)).toEqual({ x: 8, y: 8 });
    expect(clampBar({ x: 900, y: 900 }, bar, area)).toEqual({ x: 800 - 300 - 8, y: 600 - 40 - 8 });
    expect(clampBar({ x: 100, y: 100 }, bar, area)).toEqual({ x: 100, y: 100 });
  });
  it('pins a bar wider than the area to the margin', () => {
    expect(clampBar({ x: 50, y: 0 }, { w: 900, h: 40 }, area).x).toBe(8);
  });
  it('centres by default', () => {
    expect(defaultBarPos(bar, area)).toEqual({ x: 250, y: 8 });
  });
  it('reads saved preferences and ignores junk', () => {
    const store: Record<string, string> = { 'ws-vbar-place': 'above', 'ws-vbar-pos': '{"x":12,"y":30}', 'ws-vbar-autohide': '0' };
    expect(parsePrefs((k) => store[k] ?? null)).toEqual({ place: 'above', pos: { x: 12, y: 30 }, autoHide: false });
    expect(parsePrefs(() => 'nonsense')).toEqual({ place: 'float', pos: null, autoHide: false });
    expect(parsePrefs((k) => (k === 'ws-vbar-autohide' ? '1' : null)).autoHide).toBe(true);
    expect(parsePrefs((k) => (k === 'ws-vbar-pos' ? '{bad' : null)).pos).toBeNull();
  });
});

describe('filter picker presets', () => {
  it('always lists every preset, even before any layer is rendered', () => {
    const e = presetEntries([]);
    expect(e.map((p) => p.id)).toEqual(FILTER_PRESETS.map((p) => p.id));
    expect(e.every((p) => !p.rendered)).toBe(true);
    expect(e.find((p) => p.recommended)?.label).toMatch(/Manuscript ink/);
  });
  it('marks a preset rendered once its layer exists and keeps the others out of the preset list', () => {
    const layers = [{ id: 'clahe-2-5' }, { id: 'erasure' }, { id: 'original' }];
    expect(presetEntries(layers).filter((p) => p.rendered).map((p) => p.id)).toEqual(['clahe-2-5']);
    expect(otherLayers(layers).map((l) => l.id)).toEqual(['erasure']);
  });
});
