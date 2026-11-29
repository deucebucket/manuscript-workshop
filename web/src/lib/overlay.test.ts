import { describe, expect, it } from 'vitest';
import { buildIndex, buildItemsSvg, correctionText, hitTest, meanWidth, pointInPolygon, polygonArea, symbolRef, safeColour, DEFAULT_COLOUR, type OverlayItem } from './overlay';

const items: OverlayItem[] = [
  { id: 'a', class: 'text', pts: [0, 0, 4, 100, 0, 6] },
  { id: 'b', class: 'other', pts: [0, 50, 2, 100, 50, 2] },
];

describe('overlay', () => {
  it('mean width has a floor of one pixel', () => {
    expect(meanWidth([0, 0, 4, 1, 1, 6])).toBe(5);
    expect(meanWidth([0, 0, 0, 1, 1, 0])).toBe(1);
  });
  it('colours are checked before they reach markup', () => {
    expect(safeColour('#d0302f')).toBe('#d0302f');
    expect(safeColour('rgb(1, 2, 3)')).toBe('rgb(1, 2, 3)');
    expect(safeColour('red"/><script>')).toBe(DEFAULT_COLOUR);
    for (const ok of ['#fff', '#ffff', '#d0302fcc', 'red', 'Magenta', 'rgba(1,2,3,0.5)', 'hsl(10 50% 50% / 0.5)']) expect(safeColour(ok)).toBe(ok);
    for (const bad of ['url(//x)', 'url(//evil.example/x)', 'var(--a)', 'calc(1+1)', 'expression(1)', 'red;fill:url(#a)', 'red"', "red'", '<red>',
      '#ff', '#fffff', '#ggg', 'rgb(var(--a))', 'rgb(url(x))', 'rgb()', 'currentcolor', 'red ', 'rgb(1,2,3']) expect(safeColour(bad)).toBe(DEFAULT_COLOUR);
    expect(safeColour(undefined)).toBe(DEFAULT_COLOUR);
  });
  it('builds one path per item, grouped by class', () => {
    const svg = buildItemsSvg(items, { text: '#f00' });
    expect(svg.match(/<path /g)?.length).toBe(2);
    expect(svg).toContain('<g stroke="#f00"><path d="M0 0L100 0" stroke-width="5.0"/></g>');
    expect(svg).toContain(`<g stroke="${DEFAULT_COLOUR}">`);
  });
  it('hit test picks the stroke under the point, within a tolerance', () => {
    const bb = buildIndex(items);
    expect(hitTest(items, bb, 50, 1, 2)).toBe(0);
    expect(hitTest(items, bb, 50, 49, 2)).toBe(1);
    expect(hitTest(items, bb, 50, 20, 2)).toBe(-1);
    expect(hitTest(items, bb, 50, 20, 40)).toBe(0); // a wide finger tolerance reaches the nearest
  });
  it('correction text names layer and item, with an optional comment', () => {
    expect(correctionText('ink', 's1', '  ')).toBe('overlay ink item s1 marked wrong');
    expect(correctionText('ink', 's1', 'crosses a line')).toBe('overlay ink item s1 marked wrong\ncrosses a line');
  });
});

import { CORRECTION_KINDS, CORRECTION_TAG, correctionFields, correctionNote, isCorrectionKind, type Correction } from './overlay';

describe('typed corrections', () => {
  const c: Correction = { kind: 'missing-loop', layer: 'ink', layerVersion: 4, stroke: 's3', px: { x: 480.26, y: 300 }, pt: { x: 0.48, y: 0.39 }, comment: ' the loop on d ' };
  it('offers the five kinds', () => {
    expect(CORRECTION_KINDS.map((k) => k.id)).toEqual(['missing-stroke', 'missing-loop', 'extra-stroke', 'wrong-line', 'other']);
    expect(isCorrectionKind('missing-loop')).toBe(true);
    expect(isCorrectionKind('bogus')).toBe(false);
  });
  it('puts the structured fields in the note and keeps the tag', () => {
    expect(correctionFields(c)).toEqual({ kind: 'missing-loop', stroke: 's3', x: 480.3, y: 300, layer: 'ink', layer_version: 4, comment: 'the loop on d' });
    const n = correctionNote(c, 'sha');
    expect(n.tags).toEqual([CORRECTION_TAG]);
    expect(n.region).toEqual({ image: 'sha', shape: { type: 'point', x: 0.48, y: 0.39 } });
    expect(n.body).toBe('overlay ink item s3 marked wrong: Missing loop\nthe loop on d');
  });
  it('a spot with no stroke and no version', () => {
    const n = correctionNote({ ...c, stroke: null, layerVersion: null, comment: '' }, 'sha');
    expect(n.body).toBe('overlay ink marked wrong: Missing loop');
    expect(n.fields).toEqual({ kind: 'missing-loop', stroke: null, x: 480.3, y: 300, layer: 'ink', comment: '' });
  });
});

import { groupParts, mergeParts, type OverlayData, type OverlayMeta } from './overlay';
describe('split overlay layers', () => {
  const meta = (layer: string, items: number, version = 1): OverlayMeta => ({ layer, label: 'Ink', items, width: 10, height: 10, version, author: 'a' });
  it('joins <layer>.partN to <layer>, in part order, items summed', () => {
    const g = groupParts([meta('inktrace.part3', 5), meta('inktrace', 10), meta('notes', 2), meta('inktrace.part2', 7)]);
    expect(g.map((x) => x.layer)).toEqual(['inktrace', 'notes']);
    expect(g[0].parts).toEqual(['inktrace', 'inktrace.part2', 'inktrace.part3']);
    expect(g[0].items).toBe(22);
  });
  it('the joined version changes when any part changes', () => {
    const a = groupParts([meta('inktrace', 1, 4), meta('inktrace.part2', 1, 7)])[0].version;
    const b = groupParts([meta('inktrace', 1, 4), meta('inktrace.part2', 1, 8)])[0].version;
    expect(a).not.toBe(b);
  });
  it('a part without its first record stands on its own; a plain layer is unchanged', () => {
    const g = groupParts([meta('x.part2', 3), meta('y', 4)]);
    expect(g.map((x) => [x.layer, x.parts, x.items])).toEqual([['x.part2', ['x.part2'], 3], ['y', ['y'], 4]]);
  });
  it('merges the items of every part under the first part\'s frame', () => {
    const d = (items: number, styles: Record<string, string>): OverlayData => ({ layer: 'l', label: 'Ink', width: 10, height: 10, legend: 'L', styles, version: 1,
      items: Array.from({ length: items }, (_, i) => ({ id: `s${items}-${i}`, class: 'text', pts: [0, 0, 1, 1, 1, 1] })) });
    const m = mergeParts([d(2, { text: '#f00' }), d(3, { other: '#00f' })], 99);
    expect(m.items.length).toBe(5);
    expect(m.styles).toEqual({ text: '#f00', other: '#00f' });
    expect(m.version).toBe(99);
    expect(m.partOf?.['s3-2']).toEqual(['l', 1]);
  });
});

describe('filled items', () => {
  const sq = (id: string, x0: number, y0: number, x1: number, y1: number, fill = true): OverlayItem => ({
    id, class: 'object', pts: [x0, y0, 2, x1, y0, 2, x1, y1, 2, x0, y1, 2, x0, y0, 2], info: fill ? { fill: true } : {},
  });
  const big = sq('big', 0, 0, 100, 100), small = sq('small', 40, 40, 60, 60);

  it('point in polygon follows the closed ring', () => {
    expect(pointInPolygon(big.pts, 50, 50)).toBe(true);
    expect(pointInPolygon(big.pts, 150, 50)).toBe(false);
    const ell = [0, 0, 1, 10, 0, 1, 10, 10, 1, 5, 10, 1, 5, 5, 1, 0, 5, 1, 0, 0, 1]; // L-shape
    expect(pointInPolygon(ell, 2, 2)).toBe(true);
    expect(pointInPolygon(ell, 2, 8)).toBe(false);
    expect(polygonArea(big.pts)).toBe(10000);
  });
  it('a tap inside hits the item; the smallest polygon wins', () => {
    const list = [big, small];
    const bb = buildIndex(list);
    expect(hitTest(list, bb, 10, 10, 1)).toBe(0);
    expect(hitTest(list, bb, 50, 50, 1)).toBe(1);
    expect(hitTest([small, big], buildIndex([small, big]), 50, 50, 1)).toBe(0);
    expect(hitTest(list, bb, 200, 200, 1)).toBe(-1);
  });
  it('items without fill are still hit only near the stroke', () => {
    const plain = sq('plain', 0, 0, 100, 100, false);
    const bb = buildIndex([plain]);
    expect(hitTest([plain], bb, 50, 50, 1)).toBe(-1);
    expect(hitTest([plain], bb, 50, 1, 1)).toBe(0);
  });
  it('a stroke of a plain item beats the inside of a filled one', () => {
    const line: OverlayItem = { id: 'l', class: 'text', pts: [0, 50, 2, 100, 50, 2] };
    const list = [big, line];
    expect(hitTest(list, buildIndex(list), 50, 50, 2)).toBe(1);
  });
  it('draws a faint fill of the class colour under the outlines', () => {
    const svg = buildItemsSvg([big, { id: 'p', class: 'object', pts: [0, 0, 2, 5, 5, 2] }], { object: '#e0a800' });
    expect(svg.startsWith('<g stroke="none" fill="#e0a800" fill-opacity="0.12"><path d="M0 0L100 0L100 100L0 100L0 0Z"/></g>')).toBe(true);
    expect(svg.match(/<path /g)?.length).toBe(3);
    expect(svg.indexOf('fill-opacity')).toBeLessThan(svg.indexOf('stroke="#e0a800"'));
  });
});

describe('symbolRef', () => {
  it('maps "<set>:<item>" onto the symbol set id and item key', () => {
    expect(symbolRef('drawn_objects:p2_004')).toEqual({ set: 'drawn_objects', id: 'p2_004', key: 'drawn_objects:p2_004' });
    expect(symbolRef('drawn_objects:p2 004/x')?.key).toBe('drawn_objects:p2-004-x');
  });
  it('refuses anything else', () => {
    for (const bad of [undefined, 3, '', 'nocolon', ':x', 'a b:c', 'set:', 'set:///']) expect(symbolRef(bad)).toBeNull();
  });
});
