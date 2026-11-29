/** A virtualised grid: which rows to draw for a scroll position (only those near the viewport). */
export interface GridWindow { cols: number; first: number; last: number; padTop: number; padBottom: number; total: number }

/**
 * `count` items in rows of `cols` (at least 1) of height `rowH` px (gap included). With the scroller
 * at `scrollTop` showing `viewH` px, draw items [first, last) plus `overscan` rows either side;
 * the spacers above and below keep the scroll height the same as if every row were drawn.
 */
export function gridWindow(count: number, width: number, minCol: number, rowH: number, scrollTop: number, viewH: number, overscan = 3): GridWindow {
  const cols = Math.max(1, Math.floor(Math.max(0, width) / Math.max(1, minCol)));
  const rows = Math.ceil(Math.max(0, count) / cols);
  const total = rows * rowH;
  const r0 = Math.max(0, Math.floor(Math.max(0, scrollTop) / rowH) - overscan);
  const r1 = Math.min(rows, Math.ceil((Math.max(0, scrollTop) + Math.max(0, viewH)) / rowH) + overscan);
  const first = Math.min(count, r0 * cols), last = Math.min(count, Math.max(r0, r1) * cols);
  return { cols, first, last, padTop: r0 * rowH, padBottom: Math.max(0, total - Math.max(r0, r1) * rowH), total };
}
