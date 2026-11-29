import { describe, expect, it } from 'vitest';
import { fromNormalized, toNormalized } from './coords';

describe('toNormalized', () => {
  it('maps the right edge to 1 and the top to 0', () => {
    expect(toNormalized(2931, 0, 2931, 3865)).toEqual({ x: 1, y: 0 });
  });
  it('maps the middle to 0.5', () => {
    expect(toNormalized(50, 100, 100, 200)).toEqual({ x: 0.5, y: 0.5 });
  });
  it('clamps out-of-range input', () => {
    expect(toNormalized(-5, 9999, 100, 200)).toEqual({ x: 0, y: 1 });
  });
  it('gives 0,0 for a degenerate size instead of NaN', () => {
    expect(toNormalized(5, 5, 0, 0)).toEqual({ x: 0, y: 0 });
  });
});

describe('fromNormalized', () => {
  it('scales back to pixels', () => {
    expect(fromNormalized(0.5, 0.25, 200, 400)).toEqual({ x: 100, y: 100 });
  });
  it('clamps out-of-range input', () => {
    expect(fromNormalized(1.5, -1, 200, 400)).toEqual({ x: 200, y: 0 });
  });
});
