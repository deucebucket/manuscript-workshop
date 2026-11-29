/** Level-0 IIIF tiles covering a crop, so a crop is sharp without a server-side region request. */
import type { Crop } from './types';

export interface Tile { url: string; x: number; y: number; w: number; h: number }

/**
 * The scale factor to fetch: the largest power of two (<= maxScale) at which the crop still has
 * at least `wantPx` image pixels across.
 */
export function pickScale(cropPx: number, wantPx: number, maxScale = 16): number {
  let s = 1;
  while (s * 2 <= maxScale && cropPx / (s * 2) >= wantPx) s *= 2;
  return s;
}

/** Tiles (in full-resolution page pixels) that intersect the crop, at scale factor `s`. */
export function tilesFor(base: string, W: number, H: number, c: Crop, s: number, tile = 512): Tile[] {
  const step = tile * s;
  const x0 = c.x * W, y0 = c.y * H, x1 = (c.x + c.w) * W, y1 = (c.y + c.h) * H;
  const out: Tile[] = [];
  for (let ty = Math.floor(y0 / step) * step; ty < Math.min(y1, H); ty += step) {
    for (let tx = Math.floor(x0 / step) * step; tx < Math.min(x1, W); tx += step) {
      const w = Math.min(step, W - tx), h = Math.min(step, H - ty);
      out.push({ url: `${base}/${tx},${ty},${w},${h}/${Math.ceil(w / s)},/0/default.jpg`, x: tx, y: ty, w, h });
    }
  }
  return out;
}

/** A crop grown by `pad` (fraction of its own size) on each side, clamped to the page. */
export function padCrop(c: Crop, pad: number): Crop {
  const x = Math.max(0, c.x - c.w * pad), y = Math.max(0, c.y - c.h * pad);
  return { page: c.page, x, y, w: Math.min(1, c.x + c.w * (1 + pad)) - x, h: Math.min(1, c.y + c.h * (1 + pad)) - y };
}
