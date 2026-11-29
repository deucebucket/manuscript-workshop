import { describe, expect, it } from 'vitest';
import { heightFrac, sanitize } from './pagesyms';
import { stitchPlan, tileGrid } from './hipage';

describe('placed page symbols', () => {
  it('keeps good entries and clamps values', () => {
    const p = sanitize({ id: 'a', key: 'set:x', cx: 0.5, cy: 0.4, w: 9, rot: -30, flip: true, opacity: 3, color: '#aa3300' })!;
    expect(p).toMatchObject({ id: 'a', key: 'set:x', w: 1.5, rot: 330, flip: true, opacity: 1, color: '#aa3300' });
  });
  it('drops malformed entries and unsafe colours', () => {
    expect(sanitize({ key: '', cx: 0, cy: 0, w: 0.1 })).toBeNull();
    expect(sanitize({ key: 'a:b', cx: 'x', cy: 0, w: 0.1 })).toBeNull();
    expect(sanitize(null)).toBeNull();
    expect(sanitize({ key: 'a:b', cx: 0.1, cy: 0.1, w: 0.1, color: 'red;background:url(x)' })!.color).toBeNull();
  });
  it('derives height from width and aspect', () => {
    expect(heightFrac({ w: 0.1 }, 2, 3000, 4000)).toBeCloseTo((0.1 * 3000) / 2 / 4000);
  });
});

describe('stitched page plan', () => {
  const info = { width: 2972, height: 3766, tiles: [{ width: 512, scaleFactors: [1, 2, 4, 8, 16] }] };
  it('loads half then full resolution', () => {
    expect(stitchPlan(info)).toEqual([2, 1]);
  });
  it('covers the page with clipped edge tiles', () => {
    const g = tileGrid(info, 2);
    expect(g.length).toBe(3 * 4);
    const last = g[g.length - 1];
    expect(last.x + last.w).toBe(2972);
    expect(last.y + last.h).toBe(3766);
    expect(last.outW).toBe(Math.ceil(last.w / 2));
  });
});
