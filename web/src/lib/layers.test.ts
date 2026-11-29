import { describe, expect, it } from 'vitest';
import {
  atFitZoom, classifySwipe, clampDivider, dividerFromPointer, groupLayers, isValidId, layerBase, originalLayer,
  parseLayers, pickCompare, pickLayer, splitClip, stepLayer,
} from './layers';

const L = (id: string, group = 'colour', extra: object = {}) => ({ id, label: id.toUpperCase(), group, info: `about ${id}`, iiif: `/iiif-layers/m/p/k1/${id}/info.json`, ...extra });
const raw = (layers: unknown[], status = 'ready') => ({ status, version: 'filters-v1', layers });

describe('ids', () => {
  it('accepts the plain grammar only', () => {
    for (const ok of ['rgb_r', 'clahe2.5', 'a-b', 'f1r', 'x'.repeat(80)]) expect(isValidId(ok)).toBe(true);
    for (const bad of ['', '.', '..', 'a/b', 'a b', 'a?b', 'x'.repeat(81), '<s>', 5, null]) expect(isValidId(bad)).toBe(false);
  });
});

describe('layerBase', () => {
  it('returns the base for the exact shape', () => {
    expect(layerBase('/iiif-layers/m/p/k1/clahe2.5/info.json', 'm', 'p', 'clahe2.5')).toBe('/iiif-layers/m/p/k1/clahe2.5');
  });
  it.each([
    ['https://evil.example/iiif-layers/m/p/k/l/info.json'],
    ['//evil.example/iiif-layers/m/p/k/l/info.json'],
    ['/iiif/m/p/k/l/info.json'],
    ['/iiif-layers/m/p/k/l/info.json?x=1'],
    ['/iiif-layers/m/p/../l/info.json'],
    ['/iiif-layers/m/p/k/l/../info.json'],
    ['/iiif-layers/m/p/k/other/info.json'],
    ['/iiif-layers/x/p/k/l/info.json'],
    ['/iiif-layers/m/p/k/l/info.json#h'],
    ['/iiif-layers/m/p/k/l/extra/info.json'],
    ['/iiif-layers/m/p/k/l/tile.jpg'],
    ['/iiif-layers/m\\p/k/l/info.json'],
  ])('rejects %s', (u) => expect(layerBase(u, 'm', 'p', 'l')).toBeNull());
  it('rejects bad ids and non-strings', () => {
    expect(layerBase(5, 'm', 'p', 'l')).toBeNull();
    expect(layerBase('/iiif-layers/m/p/k/l/info.json', 'm/x', 'p', 'l')).toBeNull();
  });
});

describe('parseLayers', () => {
  it('keeps good layers, orders by group, drops bad ones', () => {
    const s = parseLayers(raw([
      L('otsu', 'binarised'), L('rgb_r'), L('dstretch', 'decorrelation'),
      L('bad1', 'colour', { iiif: 'http://x/iiif-layers/m/p/k/bad1/info.json' }),
      L('bad id'), L('rgb_r'), L('original', 'original'),
      L('multi', 'multispectral', { info: 'Source: X library. Credit Y' }),
    ]), 'm', 'p');
    expect(s.status).toBe('ready');
    expect(s.layers.map((l) => l.id)).toEqual(['rgb_r', 'dstretch', 'multi', 'otsu']);   // binarised last
    expect(s.layers[2].info).toBe('Source: X library. Credit Y');
    expect(s.layers[0].base).toBe('/iiif-layers/m/p/k1/rgb_r');
  });
  it('treats junk as failed with no layers', () => {
    expect(parseLayers(null, 'm', 'p')).toMatchObject({ status: 'failed', layers: [] });
    expect(parseLayers({ status: 'weird' }, 'm', 'p').status).toBe('failed');
    expect(parseLayers({ status: 'pending' }, 'm', 'p')).toMatchObject({ status: 'pending', layers: [] });
  });
  it('limits text and strips control characters, unknown group is kept as an id', () => {
    const s = parseLayers(raw([L('a', 'zz', { label: 'x'.repeat(500), info: 'ok\u0000\u0007bad' })]), 'm', 'p');
    expect(s.layers[0].label.length).toBe(80);
    expect(s.layers[0].info).toBe('okbad');
    expect(s.layers[0].group).toBe('zz');
    expect(parseLayers(raw([L('a', '<b>')]), 'm', 'p').layers[0].group).toBe('other');
  });
  it('passes the error text on, bounded', () => {
    expect(parseLayers({ status: 'failed', error: 'e'.repeat(1000), layers: [] }, 'm', 'p').error).toHaveLength(300);
  });
});

describe('originalLayer', () => {
  it('needs the page own IIIF base', () => {
    expect(originalLayer('/iiif/m/p', 'm', 'p')).toMatchObject({ id: 'original', group: 'original', base: '/iiif/m/p', original: true });
    expect(originalLayer('/iiif-layers/m/p', 'm', 'p')).toBeNull();
    expect(originalLayer('/iiif/m/q', 'm', 'p')).toBeNull();
  });
});

describe('grouping and stepping', () => {
  const ls = parseLayers(raw([L('a', 'colour'), L('b', 'colour'), L('c', 'decorrelation')]), 'm', 'p').layers;
  it('groups consecutive layers', () => {
    expect(groupLayers(ls).map((g) => [g.label, g.layers.length])).toEqual([['Colour', 2], ['Decorrelation', 1]]);
  });
  it('steps and clamps', () => {
    expect(stepLayer(ls, 'a', 1)).toBe('b');
    expect(stepLayer(ls, 'c', 1)).toBe('c');
    expect(stepLayer(ls, 'a', -1)).toBe('a');
    expect(stepLayer(ls, 'zzz', 1)).toBe('b');
    expect(stepLayer([], 'a', 1)).toBeNull();
  });
  it('pickLayer falls back on unknown ids', () => {
    expect(pickLayer(ls, 'b')).toBe('b');
    expect(pickLayer(ls, 'nope', 'a')).toBe('a');
    expect(pickLayer(ls, null)).toBeNull();
  });
});

describe('swipes', () => {
  it('left is next, right is previous', () => {
    expect(classifySwipe(-120, 10, 200)).toBe('next');
    expect(classifySwipe(120, -10, 200)).toBe('prev');
  });
  it('ignores short, slow and vertical strokes', () => {
    expect(classifySwipe(-30, 0, 100)).toBeNull();
    expect(classifySwipe(-120, 0, 1500)).toBeNull();
    expect(classifySwipe(-100, 90, 200)).toBeNull();
  });
  it('flips only near the fitted zoom', () => {
    expect(atFitZoom(1, 1)).toBe(true);
    expect(atFitZoom(1.05, 1)).toBe(true);
    expect(atFitZoom(1.5, 1)).toBe(false);
  });
});

describe('compare geometry', () => {
  const vp = { left: 0, width: 1 }, item = { left: 0, width: 1 };
  it('clips the right-hand layer at the divider', () => {
    expect(splitClip(0.5, vp, item, 1000, 2000)).toEqual({ x: 500, y: 0, w: 500, h: 2000 });
  });
  it('follows zoom and pan', () => {
    // visible span is the middle fifth, divider in its centre: that is the image centre
    expect(splitClip(0.5, { left: 0.4, width: 0.2 }, item, 1000, 10)).toEqual({ x: 500, y: 0, w: 500, h: 10 });
    expect(splitClip(0.5, { left: 0.5, width: 0.2 }, item, 1000, 10)!.x).toBeCloseTo(600);
  });
  it('shows all of B when the divider is left of the image, nothing when right of it', () => {
    expect(splitClip(0.5, { left: -2, width: 1 }, item, 1000, 10)).toEqual({ x: 0, y: 0, w: 1000, h: 10 });
    expect(splitClip(0.5, { left: 3, width: 1 }, item, 1000, 10)).toBeNull();
  });
  it('offset images and degenerate sizes', () => {
    expect(splitClip(0.5, vp, { left: 0.25, width: 0.5 }, 400, 10)).toEqual({ x: 200, y: 0, w: 200, h: 10 });
    expect(splitClip(0.5, vp, { left: 0, width: 0 }, 400, 10)).toBeNull();
  });
  it('clamps the divider', () => {
    expect(clampDivider(-1)).toBe(0.03);
    expect(clampDivider(2)).toBe(0.97);
    expect(clampDivider(NaN)).toBe(0.5);
    expect(dividerFromPointer(150, 50, 200)).toBe(0.5);
    expect(dividerFromPointer(10, 50, 200)).toBe(0.03);
    expect(dividerFromPointer(10, 50, 0)).toBe(0.5);
  });
  it('never lets A and B name the same layer', () => {
    expect(pickCompare('x', 'y', 'a', 'z')).toEqual({ a: 'z', b: 'y' });
    expect(pickCompare('x', 'y', 'a', 'y')).toEqual({ a: 'y', b: 'x' });
    expect(pickCompare('x', 'y', 'b', 'x')).toEqual({ a: 'y', b: 'x' });
    expect(pickCompare('x', 'y', 'b', 'q')).toEqual({ a: 'x', b: 'q' });
  });
});

describe('quick filters', () => {
  const L = (id: string, label: string, group = 'contrast') => ({ id, label, group, info: '', base: `/x/${id}` }) as unknown as import('./layers').FilterLayer;
  const layers = [L('original', 'Original', 'original'), L('clahe', 'CLAHE 2'), L('gamma_4', 'Gamma 4'), L('flat', 'Flattened vellum'), L('inverted', 'Inverted'), L('ink_final', 'Erasure finder', 'ink')];
  it('puts Inverted, Gamma 4 and Erasure finder first, once each, leaving the flip order alone', async () => {
    const { quickLayers, withQuick, groupLayers } = await import('./layers');
    expect(quickLayers(layers).map((l) => l.id)).toEqual(['inverted', 'gamma_4', 'ink_final']);
    const blocks = withQuick(groupLayers(layers), layers);
    expect(blocks[0].label).toBe('Quick');
    expect(blocks[0].layers.map((l) => l.id)).toEqual(['inverted', 'gamma_4', 'ink_final']);
    expect(blocks.slice(1).flatMap((b) => b.layers).length).toBe(layers.length);   // the full strip is still there
    expect(withQuick(groupLayers([layers[0], layers[1]]), [layers[0], layers[1]])[0].label).not.toBe('Quick');   // none present: no block
  });
  it('remembers the last filter without storage being required', async () => {
    const { loadLastFilter, saveLastFilter } = await import('./layers');
    expect(loadLastFilter('m')).toBeNull();
    expect(() => saveLastFilter('m', 'inverted')).not.toThrow();
  });
});

import { GROUPS as G2, parseLayers as pl2, togglePin, withPins, loadPins, savePins, withQuick as wq2, groupLayers as gl2, type FilterLayer as FL2 } from './layers';
describe('usefulness order, partial renders and pinned filters', () => {
  const mem = new Map<string, string>();
  (globalThis as { localStorage?: unknown }).localStorage ??= { getItem: (k: string) => mem.get(k) ?? null, setItem: (k: string, v: string) => void mem.set(k, v), removeItem: (k: string) => void mem.delete(k) };
  it('erasure and gamma come right after the original, binarised last', () => {
    expect(G2.map((g) => g.id).slice(0, 3)).toEqual(['original', 'erasure', 'gamma']);
    expect(G2[G2.length - 1].id).toBe('binarised');
  });
  it('reads partial and running from the server', () => {
    const iiif = (id: string) => `/iiif-layers/sample-codex/f1r/filters-v2-ab12cd34/${id}/info.json`;
    const s = pl2({ status: 'ready', version: 'filters-v2', partial: true, running: false, layers: [{ id: 'gamma4', label: 'Gamma 4 (text and lines)', group: 'gamma', info: '', iiif: iiif('gamma4') }] }, 'sample-codex', 'f1r');
    expect([s.partial, s.running, s.layers[0].id]).toEqual([true, false, 'gamma4']);
    expect(pl2({ status: 'ready', layers: [] }, 'sample-codex', 'f1r').partial).toBe(false);
  });
  it('pins toggle, survive a reload, and form a block after Quick', () => {
    const L = (id: string, group: string, label = id): FL2 => ({ id, label, group, info: '', base: `/iiif-layers/m/p/k/${id}` });
    const layers = [L('original', 'original'), L('inverted', 'contrast', 'Inverted'), L('gamma4', 'gamma', 'Gamma 4'), L('erasure', 'erasure', 'Erasure finder'), L('pca3', 'decorrelation')];
    let pins = togglePin([], 'pca3');
    pins = togglePin(pins, 'gamma4');
    expect(togglePin(pins, 'gamma4')).toEqual(['pca3']);
    savePins('sample-codex', [...pins, '../bad']);
    expect(loadPins('sample-codex')).toEqual(['pca3', 'gamma4']);
    const blocks = withPins(wq2(gl2(layers), layers), layers, ['pca3', 'gone', 'original']);
    expect(blocks.map((b) => b.group).slice(0, 2)).toEqual(['quick', 'pinned']);
    expect(blocks[0].layers.map((l) => l.id)).toEqual(['inverted', 'gamma4', 'erasure']);
    expect(blocks[1].layers.map((l) => l.id)).toEqual(['pca3']);
  });
});

describe('the built-in filter set', () => {
  // The answer of a server with no external renderer (`ws-filters`, version builtin-1).
  const key = 'builtin-1-ab12cd34';
  const B = (id: string, label: string, group: string) => ({ id, label, group, info: `About ${label}.`, iiif: `/iiif-layers/sample-codex/f1r/${key}/${id}/info.json` });
  const answer = {
    status: 'ready', version: 'builtin-1', layers: [
      B('contrast', 'Auto contrast', 'contrast'), B('local-contrast', 'Local contrast', 'contrast'), B('sharpen', 'Sharpen', 'contrast'),
      B('gamma', 'Gamma 0.6 (lighter)', 'gamma'), B('gamma-dark', 'Gamma 1.8 (darker)', 'gamma'), B('invert', 'Inverted', 'colour'),
      B('grayscale', 'Grayscale', 'colour'), B('false-colour', 'False colour (decorrelation stretch)', 'decorrelation'),
      B('red-free', 'Red-free', 'channels'), B('channel-red', 'Red channel', 'channels'), B('channel-green', 'Green channel', 'channels'), B('channel-blue', 'Blue channel', 'channels'),
    ],
  };
  it('keeps every built-in layer with its label, grouped with readable group names', async () => {
    const { parseLayers, groupLayers, groupLabel } = await import('./layers');
    const s = parseLayers(answer, 'sample-codex', 'f1r');
    expect(s.layers).toHaveLength(12);
    expect(s.version).toBe('builtin-1');
    expect(s.layers.find((l) => l.id === 'false-colour')?.label).toBe('False colour (decorrelation stretch)');
    expect(s.layers[0].base).toBe(`/iiif-layers/sample-codex/f1r/${key}/gamma`);   // gamma group ranks first
    expect(groupLayers(s.layers).map((g) => g.label)).toEqual(['Gamma', 'Contrast', 'Colour', 'Channels', 'Decorrelation']);
    expect(groupLabel('channels')).toBe('Channels');
  });
  it('offers Inverted and Local contrast as quick filters', async () => {
    const { parseLayers, quickLayers } = await import('./layers');
    const s = parseLayers(answer, 'sample-codex', 'f1r');
    expect(quickLayers(s.layers).map((l) => l.id)).toEqual(['invert', 'local-contrast']);
  });
  it('splits a built-in layer against the original', async () => {
    const { pickCompare, splitClip } = await import('./layers');
    expect(pickCompare('original', 'invert', 'b', 'false-colour')).toEqual({ a: 'original', b: 'false-colour' });
    expect(splitClip(0.5, { left: 0, width: 1 }, { left: 0, width: 1 }, 600, 400)).toEqual({ x: 300, y: 0, w: 300, h: 400 });
  });
});

describe('layerWait (a picker waiting on a server render)', () => {
  it('maps the server state to found, wait or a clear error', async () => {
    const { layerWait } = await import('./layers');
    const st = (o: object) => ({ status: 'ready' as const, version: '', layers: [], error: null, ...o });
    expect(layerWait(st({}), true).s).toBe('found');
    expect(layerWait(st({ status: 'pending' }), false).s).toBe('wait');
    expect(layerWait(st({ partial: true, running: true }), false).s).toBe('wait');
    expect(layerWait(st({ status: 'disabled' }), false)).toMatchObject({ s: 'error' });
    expect(layerWait(st({ status: 'failed', error: 'no memory' }), false)).toMatchObject({ s: 'error', note: expect.stringContaining('no memory') });
    expect(layerWait(st({}), false)).toMatchObject({ s: 'error' });
  });
});
