import { describe, expect, it } from 'vitest';
import { gridWindow } from './virtual';

describe('gridWindow', () => {
  it('draws only the rows near the viewport', () => {
    const w = gridWindow(4000, 400, 80, 100, 5000, 600, 2);   // 5 columns, 800 rows
    expect(w.cols).toBe(5);
    expect(w.first).toBe((50 - 2) * 5);
    expect(w.last).toBe((56 + 2) * 5);
    expect(w.padTop + (w.last - w.first) / 5 * 100 + w.padBottom).toBe(w.total);
    expect(w.total).toBe(80000);
  });
  it('starts at the top and never passes the end', () => {
    const top = gridWindow(7, 300, 80, 90, 0, 900);
    expect(top).toMatchObject({ cols: 3, first: 0, last: 7, padTop: 0, padBottom: 0, total: 270 });
    const end = gridWindow(100, 400, 80, 100, 99999, 500, 1);
    expect(end.last).toBe(100);
    expect(end.padBottom).toBe(0);
  });
  it('a zero-width box still has one column, an empty list draws nothing', () => {
    expect(gridWindow(10, 0, 80, 100, 0, 500).cols).toBe(1);
    expect(gridWindow(0, 400, 80, 100, 0, 500)).toMatchObject({ first: 0, last: 0, total: 0 });
  });
});
