import { describe, expect, it } from 'vitest';
import { restack, stageOrder, addSlot, anchorPoint, aspect, baseSize, compositionSvg, emptyTerm, History, lastStage, newLayer, removeSlot, slugKey, snap, thumbSvg, type Equation, type SymbolItem } from './lab';

const stem: SymbolItem = { id: 'stem', key: 'parts:stem', name: 'stem', svg: '<svg viewBox="0 0 20 40"><path d="M10 0V40"/></svg>',
  anchors: [{ name: 'top', x: 0.5, y: 0 }, { name: 'bottom', x: 0.5, y: 1 }], tags: [], source: null };
const items = new Map([[stem.key, stem]]);

describe('symbol lab', () => {
  it('sizes symbols by their viewBox', () => {
    expect(aspect(stem.svg)).toBe(0.5);
    expect(baseSize(stem.svg)).toEqual({ w: 100, h: 200 });
  });
  it('maps anchors through rotation and flips', () => {
    const l = { ...newLayer('parts:stem', 500, 500), rotation: 90 };
    const top = anchorPoint(l, stem.anchors[0], baseSize(stem.svg));
    expect(top.x).toBeCloseTo(600);
    expect(top.y).toBeCloseTo(500);
    const f = { ...newLayer('parts:stem', 0, 0), flip_y: true };
    expect(anchorPoint(f, stem.anchors[0], baseSize(stem.svg)).y).toBeCloseTo(100);
  });
  it('snaps an anchor onto a near one, not a far one', () => {
    const a = newLayer('parts:stem', 500, 500);          // bottom anchor at (500, 600)
    const b = newLayer('parts:stem', 505, 708);          // top anchor at (505, 608)
    expect(snap([a, b], 1, items)).toEqual({ dx: -5, dy: -8 });
    const far = newLayer('parts:stem', 600, 900);
    expect(snap([a, far], 1, items)).toBeNull();
  });
  it('undoes and redoes', () => {
    const h = new History<number[]>();
    h.push([1]); h.push([1, 2]);
    expect(h.undo([1, 2, 3])).toEqual([1, 2]);
    expect(h.undo([1, 2])).toEqual([1]);
    expect(h.redo([1])).toEqual([1, 2]);
    expect(h.canRedo).toBe(true);
  });
  it('zooms palette thumbnails to the ink box', () => {
    const t = thumbSvg({ svg: '<svg xmlns="x" viewBox="0 0 1600 1800" width="160" height="180"><path/></svg>', bbox: [500, 1000, 1100, 1400] });
    expect(t).toBe('<svg xmlns="x" viewBox="428 828 744 744"><path/></svg>');
    expect(thumbSvg({ svg: '<svg viewBox="0 0 1 1"/>', bbox: null })).toBe('<svg viewBox="0 0 1 1"/>');
  });
  it('exports a standalone svg and slugs names', () => {
    const svg = compositionSvg([{ ...newLayer('parts:stem', 100, 100), color: '#aa0000' }], items);
    expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" viewBox="30 -20 140 240"')).toBe(true);
    expect(svg).toContain('mask-type="alpha"');
    expect(svg).toContain('fill="#aa0000"');
    expect(slugKey('My Try!', ['my-try'])).toBe('my-try-2');
    const withBg = compositionSvg([newLayer('parts:stem', 500, 500)], items, 20, { dataUrl: 'data:image/jpeg;base64,abc', opacity: 0.75, mode: 'under' });
    expect(withBg).toContain('viewBox="0 0 1000 1000"');
    expect(withBg).toContain('href="data:image/jpeg;base64,abc"');
    expect(withBg).toContain('opacity="0.75"');
  });
});

describe('equations', () => {
  const eq = (): Equation => ({ name: 'e', notes: '', left: [emptyTerm()], ops: [], result: null, overlay_opacity: 0.5 });
  it('adds and removes slots with their operators', () => {
    let e = addSlot(addSlot(eq()));
    expect([e.left.length, e.ops]).toEqual([3, ['+', '+']]);
    e = { ...e, ops: ['→', '+'] };
    expect(removeSlot(e, 0).ops).toEqual(['+']);
    expect(removeSlot(e, 2).ops).toEqual(['→']);
    expect(removeSlot(eq(), 0).left.length).toBe(1);
  });
  it('previews the stage after the last arrow', () => {
    const e = { ...addSlot(addSlot(addSlot(eq()))), ops: ['+', '→', '+'] as Equation['ops'] };
    expect(lastStage(e)).toEqual([2, 3]);
    expect(lastStage({ left: e.left, ops: ['+', '+', '+'] })).toEqual([0, 1, 2, 3]);
  });
});

describe('equation layer order', () => {
  it('raises, lowers and moves terms to the front or back', () => {
    const t = () => emptyTerm();
    let e: Equation = { name: 'e', notes: '', left: [t(), t(), t()], ops: ['+', '+'], result: null, overlay_opacity: 0.5 };
    expect(stageOrder(e)).toEqual([0, 1, 2]);
    e = restack(e, 0, 'front');
    expect(stageOrder(e)).toEqual([1, 2, 0]);
    e = restack(e, 0, 'down');
    expect(stageOrder(e)).toEqual([1, 0, 2]);
    e = restack(e, 2, 'back');
    expect(stageOrder(e)).toEqual([2, 1, 0]);
    expect(stageOrder(restack(e, 1, 'up'))).toEqual([2, 0, 1]);
  });
});

import { inkCentre, inkFrac, keepPivot, placeNew } from './lab';

describe('ink boxes and placement', () => {
  const glyph: SymbolItem = { id: 'g', key: 'g:g', name: 'g', svg: '<svg viewBox="0 0 1600 3200"><path d="M0 0"/></svg>',
    bbox: [600, 2200, 1000, 2600], anchors: [], tags: [], source: null };
  const part: SymbolItem = { ...glyph, id: 'p', key: 'g:p', bbox: [700, 2300, 900, 2500] };
  const its = new Map([[glyph.key, glyph], [part.key, part]]);
  it('reads the ink box as fractions of the frame', () => {
    expect(inkFrac(glyph)).toEqual([0.375, 0.6875, 0.625, 0.8125]);
    expect(inkFrac(stem)).toEqual([0, 0, 1, 1]);
  });
  it('scales a small glyph so its ink is the target size, centred where asked', () => {
    const l = placeNew(glyph, [], its, { x: 400, y: 300 }, 300);
    expect(l.scale).toBeCloseTo(300 / 25);
    const c = inkCentre(l, glyph);
    expect(c.x).toBeCloseTo(400); expect(c.y).toBeCloseTo(300);
  });
  it('a part drawn in the same frame lines up with the glyph already there', () => {
    const g = placeNew(glyph, [], its, { x: 400, y: 300 });
    const p = placeNew(part, [g], its, { x: 900, y: 900 });
    expect([p.x, p.y, p.scale]).toEqual([g.x, g.y, g.scale]);
  });
  it('keeps the ink centre still while scaling and turning', () => {
    const a = placeNew(glyph, [], its, { x: 500, y: 500 });
    const b = keepPivot(a, { ...a, scale: a.scale * 2, rotation: 40 }, glyph);
    const c0 = inkCentre(a, glyph), c1 = inkCentre(b, glyph);
    expect(c1.x).toBeCloseTo(c0.x); expect(c1.y).toBeCloseTo(c0.y);
  });
});

import { localToCanvas as l2c, newLayer as nl, effectiveBBox, normalizeSymbolSvg, padSymbolFrame, safeCanvasSvg, viewBoxOf } from './lab';
describe('localToCanvas', () => {
  it('matches the SVG transform: translate, rotate, scale with flips', () => {
    const l = { ...nl('s', 100, 50), scale: 2, rotation: 90 };
    const p = l2c(l, { x: 10, y: 0 });
    expect(p.x).toBeCloseTo(100);
    expect(p.y).toBeCloseTo(70);
    const f = l2c({ ...l, rotation: 0, flip_x: true }, { x: 10, y: 5 });
    expect(f).toEqual({ x: 80, y: 60 });
  });
});

describe('Wide-frame crop normalization and frame tools', () => {
  const wideA: SymbolItem = {
    id: 'a', key: 'sample-glyphs:a', name: 'a',
    svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 3550" width="160" height="355"><path d="M574 2233 L1025 2233 L1025 2547 L574 2547 Z"/></svg>',
    bbox: null, anchors: [], tags: [], source: null,
  };
  const wideB: SymbolItem = {
    id: 'at148', key: 'sample-glyphs:at148', name: 'at148',
    svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 3550"><path d="M-600 768 L2147 768 L2147 2553 L-600 2553 Z"/></svg>',
    bbox: null, anchors: [], tags: [], source: null,
  };
  it('computes effectiveBBox and auto-scales bbox-less v3 glyphs on placement', () => {
    expect(effectiveBBox(wideA)).toEqual([574, 2233, 1025, 2547]);
    const thumb = thumbSvg(wideA);
    expect(thumb).not.toContain('0 0 1600 3550');
    const l = placeNew(wideA, [], new Map([[wideA.key, wideA]]), { x: 500, y: 500 }, 300);
    expect(l.scale).toBeGreaterThan(8);
    const c = inkCentre(l, wideA);
    expect(c.x).toBeCloseTo(500);
    expect(c.y).toBeCloseTo(500);
  });
  it('expands viewBox when v3 paths hang out of the nominal 0 0 1600 3550 window', () => {
    const safe = safeCanvasSvg(wideB);
    const vb = viewBoxOf(safe)!;
    expect(vb[0]).toBeLessThanOrEqual(-600);
    expect(vb[0] + vb[2]).toBeGreaterThanOrEqual(2147);
  });
  it('normalizes and grows/pads a symbol frame', () => {
    const norm = normalizeSymbolSvg(wideA.svg, 0.12);
    const vb0 = viewBoxOf(norm.svg)!;
    expect(vb0[2]).toBeLessThan(700);
    const grown = padSymbolFrame(norm.svg, 0.25);
    const vb1 = viewBoxOf(grown)!;
    expect(vb1[2]).toBeGreaterThan(vb0[2]);
  });
});
