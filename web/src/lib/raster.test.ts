import { describe, expect, it } from 'vitest';
import { contours, contoursPath, diff, fillGap, loopArea, newMask, smooth, snapToEdge, type Mask } from './raster';

const ring = (gapX?: number): Mask => {   // a 24x24 square ring, 4 px thick, optionally with a vertical gap in its top bar
  const m = newMask(40, 40);
  for (let y = 8; y < 32; y++) for (let x = 8; x < 32; x++) {
    const inner = x >= 12 && x < 28 && y >= 12 && y < 28;
    if (!inner) m.d[y * 40 + x] = 1;
  }
  if (gapX !== undefined) for (let y = 8; y < 12; y++) for (let x = gapX; x < gapX + 2; x++) m.d[y * 40 + x] = 0;   // a 2 px gap
  return m;
};

describe('raster editing', () => {
  it('fills a closed gap and refuses open background', () => {
    const m = ring();
    const hole = fillGap(m, 20, 20, 1000);
    expect(hole?.length).toBe(16 * 16);
    expect(fillGap(m, 2, 2, 100000)).toBeNull();     // background reaches the edge
    expect(fillGap(m, 9, 9, 1000)).toBeNull();       // on ink
    expect(fillGap(m, 20, 20, 100)).toBeNull();      // too big
  });
  it('a gap in the ring is open, so a fill leaks out and is refused', () => {
    expect(fillGap(ring(18), 20, 20, 100000)).toBeNull();
  });
  it('snaps to the stroke edge', () => {
    const m = ring();
    expect(snapToEdge(m, 20, 20, 2)).toEqual([20, 20]);          // far from ink: stays
    expect(snapToEdge(m, 11, 20, 2)).toEqual([11, 20]);          // already touching ink
    expect(snapToEdge(m, 14, 20, 2)).toEqual([12, 20]);          // two pixels off: pulled to the edge
    expect(snapToEdge(m, 9, 9, 2)).toEqual([9, 9]);              // on ink
  });
  it('smoothing closes a hairline gap into one closed outline', () => {
    const gapped = ring(18);
    expect(contours(gapped).length).toBe(1);                     // a C shape: a single loop
    const closed = smooth(gapped, 0.6);
    const loops = contours(closed);
    expect(loops.length).toBe(2);                                // outer boundary and the inner hole: the ring is closed
    const areas = loops.map(loopArea).sort((a, b) => a - b);
    expect(areas[0] * areas[1]).toBeLessThan(0);                 // opposite orientations: outline and hole
    // the repaired contour is smooth: far fewer corner points than the staircase had
    const path = contoursPath(loops, 1, 0, 0);
    expect(path.split('Q').length).toBeLessThan(loops.reduce((n, l) => n + l.length, 0));   // fewer curve points than staircase points
    expect(path.endsWith('Z')).toBe(true);
  });
  it('strength 0 leaves the mask unchanged and the diff reports adds and removals', () => {
    const m = ring(18);
    expect(smooth(m, 0).d).toEqual(m.d);
    const after = smooth(m, 0.7);
    const d = diff(m, after);
    expect(d.added.length).toBeGreaterThan(0);
    expect(d.added.some((i) => i % 40 === 18 || i % 40 === 19)).toBe(true);   // the gap pixels are added
    expect(diff(m, m)).toEqual({ added: [], removed: [] });
  });
  it('contours of a single pixel is one small loop', () => {
    const m = newMask(5, 5); m.d[12] = 1;
    const l = contours(m);
    expect(l.length).toBe(1);
    expect(Math.abs(loopArea(l[0]))).toBeCloseTo(0.5, 1);
  });
});
