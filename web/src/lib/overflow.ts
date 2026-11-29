// Toolbars fold into a "More" menu when narrow: how many buttons fit in a row.

/** The number of leading items that fit in `available` px. When not all fit, room is kept for the
 *  "More" button. `pinned` items at the front never fold (they are counted first). */
export function fitCount(widths: number[], available: number, moreWidth: number, gap = 0, pinned = 0): number {
  const total = widths.reduce((a, w) => a + w, 0) + gap * Math.max(0, widths.length - 1);
  if (total <= available) return widths.length;
  let used = moreWidth;
  let n = 0;
  for (const w of widths) {
    const add = w + gap;
    if (used + add > available && n >= pinned) break;
    used += add;
    n++;
  }
  return n;
}
