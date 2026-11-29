import { describe, expect, it } from 'vitest';
import { FIT_SCALE, fitLine } from './fitline';

describe('fit to line', () => {
  it('spans the box when the stretch is within limits', () => {
    const r = fitLine(10, 300, 20, 'line');
    expect(r.size).toBeCloseTo(15.6);
    expect(10 * r.size * r.scaleX).toBeCloseTo(300);
  });
  it('caps the stretch, then shrinks the size for a line far too wide', () => {
    expect(fitLine(4, 300, 20, 'line').scaleX).toBe(FIT_SCALE[1]);
    const r = fitLine(60, 300, 20, 'line');
    expect(r.scaleX).toBe(FIT_SCALE[0]);
    expect(60 * r.size * r.scaleX).toBeCloseTo(300);
  });
  it('natural size never stretches, only shrinks', () => {
    expect(fitLine(10, 300, 20, 'natural')).toEqual({ size: 15.600000000000001, scaleX: 1 });
    const r = fitLine(60, 300, 20, 'natural');
    expect(r.scaleX).toBe(1);
    expect(60 * r.size).toBeCloseTo(300);
    expect(fitLine(0, 300, 20, 'line').scaleX).toBe(1);
  });
});
