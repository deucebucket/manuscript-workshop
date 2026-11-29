/**
 * Crops of a line (or a unit of one) that never cut the line's own ink: the crop grows to the extent of the
 * strokes the tracer attributes to the line, so tall ascenders, letters that reach over their
 * neighbours and descenders are inside it. Without stroke data it grows by 0.8 line pitch above and below.
 */
export interface Box { x: number; y: number; w: number; h: number }
export interface Extent { x0: number; y0: number; x1: number; y1: number }
export interface StrokeItem { class: string; pts: number[]; info?: Record<string, string | number | boolean> }

/** Padding around the grown crop, in page pixels. */
export const PAD_PX = 12;
/** Vertical growth, in line pitches, when there is no stroke data. */
export const FALLBACK_PITCH = 0.8;

/** The line number inside a line id: "p43:10" and "10" both give "10". */
export const lineNumber = (id: string) => id.includes(':') ? id.slice(id.lastIndexOf(':') + 1) : id;

/** Does a stroke belong to the line? Text strokes by their line; crossing strokes by the line they started on. */
export function owns(it: StrokeItem, n: string): boolean {
  const i = it.info ?? {};
  if (it.class === 'text') return String(i.line ?? '') === n;
  if (it.class === 'cross') return String(i.origin ?? i.line ?? '') === n;
  return false;
}

/** Extent (fractions of the page) of a stroke's points, thickened by its widths. */
function strokeExtent(pts: number[], ow: number, oh: number): Extent | null {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (let i = 0; i + 2 < pts.length + 0; i += 3) {
    const r = pts[i + 2] / 2;
    x0 = Math.min(x0, pts[i] - r); x1 = Math.max(x1, pts[i] + r);
    y0 = Math.min(y0, pts[i + 1] - r); y1 = Math.max(y1, pts[i + 1] + r);
  }
  return x0 === Infinity ? null : { x0: x0 / ow, y0: y0 / oh, x1: x1 / ow, y1: y1 / oh };
}

/** The union extent of the strokes owned by a line, optionally only those overlapping the x-range [xa, xb] (fractions). */
export function ownedExtent(items: StrokeItem[], ow: number, oh: number, n: string, xRange?: [number, number]): Extent | null {
  let out: Extent | null = null;
  for (const it of items) {
    if (!owns(it, n)) continue;
    const e = strokeExtent(it.pts, ow, oh);
    if (!e || (xRange && (e.x1 < xRange[0] || e.x0 > xRange[1]))) continue;
    out = out ? { x0: Math.min(out.x0, e.x0), y0: Math.min(out.y0, e.y0), x1: Math.max(out.x1, e.x1), y1: Math.max(out.y1, e.y1) } : e;
  }
  return out;
}

/** Line pitch (fraction of page height): the median gap between neighbouring line centres, else the box height over 0.66. */
export function linePitch(boxes: Box[], fallbackH: number): number {
  const ys = boxes.map((b) => b.y + b.h / 2).sort((a, b) => a - b);
  const gaps = ys.slice(1).map((y, i) => y - ys[i]).filter((g) => g > 0.002).sort((a, b) => a - b);
  return gaps.length ? gaps[Math.floor(gaps.length / 2)] : fallbackH / 0.66;
}

export interface Grown { crop: Box; /** the part that is the line's own (box and owned ink); the rest is foreign context */ own: Box; fromInk: boolean }

/**
 * The crop for a line box or a unit's region: the union of the box and the line's own ink extent, padded;
 * with no owned ink, the box grown by 0.8 pitch above and below.
 */
export function growCrop(box: Box, ext: Extent | null, pitch: number, W: number, H: number): Grown {
  let x0 = box.x, y0 = box.y, x1 = box.x + box.w, y1 = box.y + box.h;
  if (ext) { x0 = Math.min(x0, ext.x0); y0 = Math.min(y0, ext.y0); x1 = Math.max(x1, ext.x1); y1 = Math.max(y1, ext.y1); }
  else { y0 -= FALLBACK_PITCH * pitch; y1 += FALLBACK_PITCH * pitch; }
  const own = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
  const px = PAD_PX / W, py = PAD_PX / H;
  x0 = Math.max(0, x0 - px); y0 = Math.max(0, y0 - py); x1 = Math.min(1, x1 + px); y1 = Math.min(1, y1 + py);
  return { crop: { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, own, fromInk: !!ext };
}

/** Share of a line's owned stroke points that lie inside a crop (fractions of the page). */
export function inkInside(items: StrokeItem[], ow: number, oh: number, n: string, c: Box): { inside: number; total: number } {
  let inside = 0, total = 0;
  for (const it of items) {
    if (!owns(it, n)) continue;
    for (let i = 0; i + 2 < it.pts.length + 0; i += 3) {
      total++;
      const x = it.pts[i] / ow, y = it.pts[i + 1] / oh;
      if (x >= c.x && x <= c.x + c.w && y >= c.y && y <= c.y + c.h) inside++;
    }
  }
  return { inside, total };
}
