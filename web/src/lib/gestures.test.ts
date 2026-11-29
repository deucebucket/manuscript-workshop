import { describe, expect, it } from 'vitest';
import { classifyPress } from './gestures';

const at = (x: number, y: number, t: number) => ({ x, y, t });

describe('classifyPress', () => {
  it('520 ms with 3 px of movement is a long-press', () => {
    expect(classifyPress(at(10, 10, 0), at(13, 10, 520))).toBe('longpress');
  });
  it('520 ms with 12 px of movement is a drag', () => {
    expect(classifyPress(at(10, 10, 0), at(22, 10, 520))).toBe('drag');
  });
  it('120 ms is a tap', () => {
    expect(classifyPress(at(10, 10, 0), at(11, 10, 120))).toBe('tap');
  });
  it('exactly 500 ms and exactly 8 px still count as a long-press', () => {
    expect(classifyPress(at(0, 0, 0), at(8, 0, 500))).toBe('longpress');
  });
  it('a quick flick over 8 px is a drag', () => {
    expect(classifyPress(at(0, 0, 0), at(0, 30, 100))).toBe('drag');
  });
  it('diagonal drift is measured as distance, not per axis', () => {
    expect(classifyPress(at(0, 0, 0), at(6, 6, 600))).toBe('drag');
  });
});

import { clampView, panView, pinchView, toCanvasPt, zoomAt } from './gestures';

describe('canvas view', () => {
  const r = { left: 0, top: 100, width: 400, height: 600 };   // a 400 px square drawn 100 px down the box
  const v = { x: 0, y: 0, w: 1000 };
  it('maps client points through a letterboxed square', () => {
    expect(toCanvasPt(v, r, 200, 400)).toEqual({ x: 500, y: 500 });
    expect(toCanvasPt(v, r, 0, 200)).toEqual({ x: 0, y: 0 });
  });
  it('pinching apart zooms in and keeps the midpoint fixed', () => {
    const n = pinchView(v, r, { x: 150, y: 400 }, { x: 250, y: 400 }, { x: 100, y: 400 }, { x: 300, y: 400 }, 1000);
    expect(n.w).toBeCloseTo(500);
    const mid = toCanvasPt(n, r, 200, 400);
    expect(mid.x).toBeCloseTo(500); expect(mid.y).toBeCloseTo(500);
  });
  it('pans with one finger and clamps zoom', () => {
    expect(panView({ x: 0, y: 0, w: 500 }, r, { x: 100, y: 100 }, { x: 140, y: 100 }, 1000).x).toBeCloseTo(-50);
    expect(clampView({ x: 0, y: 0, w: 5 }, 1000).w).toBe(100);
    expect(zoomAt(v, r, 200, 400, 2, 1000).w).toBe(500);
  });
});

import { handleDelta, isDoubleTap } from './gestures';
describe('double-tap and the rotate handle', () => {
  it('two taps 200 ms and 5 px apart are a double-tap; 500 ms apart are not', () => {
    expect(isDoubleTap({ x: 0, y: 0, t: 0 }, { x: 5, y: 0, t: 200 })).toBe(true);
    expect(isDoubleTap({ x: 0, y: 0, t: 0 }, { x: 5, y: 0, t: 500 })).toBe(false);
    expect(isDoubleTap({ x: 0, y: 0, t: 0 }, { x: 60, y: 0, t: 100 })).toBe(false);
    expect(isDoubleTap(null, { x: 0, y: 0, t: 0 })).toBe(false);
  });
  it('a quarter turn outward doubles the size and turns 90 degrees', () => {
    const d = handleDelta({ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 0, y: 20 });
    expect(d.k).toBeCloseTo(2);
    expect(d.deg).toBeCloseTo(90);
  });
  it('crossing the -x axis takes the short way round', () => {
    const d = handleDelta({ x: 0, y: 0 }, { x: -10, y: 1 }, { x: -10, y: -1 });
    expect(Math.abs(d.deg)).toBeLessThan(20);
  });
});
