import { describe, expect, it } from 'vitest';
import { growCrop, inkInside, lineNumber, linePitch, ownedExtent, owns, type Box, type StrokeItem } from './linecrop';

const stroke = (cls: string, info: Record<string, string>, ...pts: number[]): StrokeItem => ({ class: cls, info, pts });
const OW = 1000, OH = 2000;

describe('line crops', () => {
  it('line ids and ownership', () => {
    expect(lineNumber('p43:10')).toBe('10');
    expect(lineNumber('3')).toBe('3');
    expect(owns(stroke('text', { line: '10' }), '10')).toBe(true);
    expect(owns(stroke('text', { line: '9' }), '10')).toBe(false);
    expect(owns(stroke('cross', { line: '11', origin: '10' }), '10')).toBe(true);   // started on line 10
    expect(owns(stroke('cross', { line: '10', origin: '9' }), '10')).toBe(false);
    expect(owns(stroke('other', { line: '10' }), '10')).toBe(false);
  });
  it('the crop covers a tall ascender and a descender that stick out of the nominal box', () => {
    const box: Box = { x: 0.2, y: 0.5, w: 0.6, h: 0.014 };                 // nominal line box
    const items = [
      stroke('text', { line: '5' }, 300, 1000, 6, 300, 1022, 6),         // within the box (y 0.5-0.511)
      stroke('text', { line: '5' }, 500, 930, 8, 500, 1015, 8),          // tall ascender up to y=926 -> 0.463
      stroke('text', { line: '5' }, 700, 1010, 6, 700, 1075, 6),         // descender down to 1078 -> 0.539
      stroke('text', { line: '4' }, 400, 880, 6, 400, 960, 6),           // the line above: foreign
    ];
    const ext = ownedExtent(items, OW, OH, '5')!;
    expect(ext.y0).toBeLessThan(0.465); expect(ext.y1).toBeGreaterThan(0.538);
    const g = growCrop(box, ext, 0.021, OW, OH);
    expect(g.fromInk).toBe(true);
    expect(g.crop.y).toBeLessThan(ext.y0); expect(g.crop.y + g.crop.h).toBeGreaterThan(ext.y1);
    const r = inkInside(items, OW, OH, '5', g.crop);
    expect(r.inside / r.total).toBe(1);
    // the nominal box alone would have cut them
    expect(inkInside(items, OW, OH, '5', box).inside / r.total).toBeLessThan(0.99);
  });
  it('a unit crop only grows with the strokes over it', () => {
    const items = [stroke('text', { line: '5' }, 100, 990, 6, 100, 1060, 6), stroke('text', { line: '5' }, 800, 940, 6, 800, 1000, 6)];
    const unit: Box = { x: 0.08, y: 0.5, w: 0.04, h: 0.014 };
    const ext = ownedExtent(items, OW, OH, '5', [unit.x, unit.x + unit.w])!;
    expect(ext.y0).toBeGreaterThan(0.49);     // the stroke at x=0.8 (higher) is not over this unit
    expect(ext.y1).toBeGreaterThan(0.529);
  });
  it('without ink it grows by 0.8 pitch and pads 12 px', () => {
    const box: Box = { x: 0.2, y: 0.5, w: 0.6, h: 0.014 };
    const g = growCrop(box, null, 0.02, OW, OH);
    expect(g.fromInk).toBe(false);
    expect(g.own.y).toBeCloseTo(0.5 - 0.016); expect(g.own.h).toBeCloseTo(0.014 + 0.032);
    expect(g.crop.y).toBeCloseTo(0.5 - 0.016 - 12 / OH); expect(g.crop.x).toBeCloseTo(0.2 - 12 / OW);
    expect(growCrop({ x: 0, y: 0, w: 1, h: 0.01 }, null, 0.02, OW, OH).crop.y).toBe(0);   // clamped to the page
  });
  it('pitch is the median gap between line centres', () => {
    const bs = [0.1, 0.12, 0.141, 0.162].map((y) => ({ x: 0, y, w: 1, h: 0.014 }));
    expect(linePitch(bs, 0.014)).toBeCloseTo(0.021, 2);
    expect(linePitch([], 0.0132)).toBeCloseTo(0.02, 2);
  });
});
