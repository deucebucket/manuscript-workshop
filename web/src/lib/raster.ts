/** Pixel-level glyph editing: gap fill, snapping, smoothing, diffing and contour tracing on an ink mask. */

/** A mask: one byte per pixel, nonzero is ink. */
export interface Mask { w: number; h: number; d: Uint8Array }
export const newMask = (w: number, h: number): Mask => ({ w, h, d: new Uint8Array(w * h) });
const at = (m: Mask, x: number, y: number) => (x < 0 || y < 0 || x >= m.w || y >= m.h ? 0 : m.d[y * m.w + x]);

/**
 * The pixels of the empty gap a tap lands in, if that gap is closed in by ink on all sides
 * (4-connected). `null` if the tap is on ink, the area reaches the edge of the image (open
 * background) or grows past `maxArea`, so a fill can never flood the page.
 */
export function fillGap(m: Mask, sx: number, sy: number, maxArea: number): number[] | null {
  if (sx < 0 || sy < 0 || sx >= m.w || sy >= m.h || at(m, sx, sy)) return null;
  const seen = new Uint8Array(m.w * m.h), out: number[] = [], todo = [sy * m.w + sx];
  seen[todo[0]] = 1;
  while (todo.length) {
    const i = todo.pop()!, x = i % m.w, y = (i / m.w) | 0;
    if (x === 0 || y === 0 || x === m.w - 1 || y === m.h - 1) return null;
    out.push(i);
    if (out.length > maxArea) return null;
    for (const j of [i - 1, i + 1, i - m.w, i + m.w]) if (!seen[j] && !m.d[j]) { seen[j] = 1; todo.push(j); }
  }
  return out;
}

/**
 * Snap a pixel to the stroke edge: if it is empty and within `radius` of ink, the nearest empty pixel
 * that touches ink (8-neighbourhood); pixels already on ink or far from any stay where they are.
 */
export function snapToEdge(m: Mask, x: number, y: number, radius = 2): [number, number] {
  const touches = (px: number, py: number) => {
    for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) if ((dx || dy) && at(m, px + dx, py + dy)) return true;
    return false;
  };
  if (at(m, x, y) || touches(x, y)) return [x, y];
  let best: [number, number] | null = null, bd = Infinity;
  for (let dy = -radius; dy <= radius; dy++) for (let dx = -radius; dx <= radius; dx++) {
    const px = x + dx, py = y + dy, d = dx * dx + dy * dy;
    if (d < bd && d <= radius * radius && px >= 0 && py >= 0 && px < m.w && py < m.h && !at(m, px, py) && touches(px, py)) { best = [px, py]; bd = d; }
  }
  return best ?? [x, y];
}

function morph(m: Mask, r: number, grow: boolean): Mask {
  const o = newMask(m.w, m.h);
  for (let y = 0; y < m.h; y++) for (let x = 0; x < m.w; x++) {
    let hit = grow ? 0 : 1;
    for (let dy = -r; dy <= r && (grow ? !hit : hit); dy++) for (let dx = -r; dx <= r; dx++) {
      if (dx * dx + dy * dy > r * r + 0.5) continue;
      const v = at(m, x + dx, y + dy) ? 1 : 0;
      if (grow && v) { hit = 1; break; }
      if (!grow && !v) { hit = 0; break; }
    }
    o.d[y * m.w + x] = hit ? 1 : 0;
  }
  return o;
}

function blur(m: Mask, sigma: number): Float32Array {
  const r = Math.max(1, Math.ceil(sigma * 2.5)), k: number[] = [];
  let sum = 0;
  for (let i = -r; i <= r; i++) { const v = Math.exp(-(i * i) / (2 * sigma * sigma)); k.push(v); sum += v; }
  const tmp = new Float32Array(m.w * m.h), out = new Float32Array(m.w * m.h);
  for (let y = 0; y < m.h; y++) for (let x = 0; x < m.w; x++) { let s = 0; for (let i = -r; i <= r; i++) s += k[i + r] * (at(m, x + i, y) ? 1 : 0); tmp[y * m.w + x] = s / sum; }
  for (let y = 0; y < m.h; y++) for (let x = 0; x < m.w; x++) { let s = 0; for (let i = -r; i <= r; i++) { const yy = y + i; s += k[i + r] * (yy < 0 || yy >= m.h ? 0 : tmp[yy * m.w + x]); } out[y * m.w + x] = s / sum; }
  return out;
}

/**
 * Smooth a mask: a small morphological close (joins hairline gaps), a Gaussian blur and a threshold
 * (rounds the staircase). `strength` is 0 (unchanged) to 1 (close radius 2 px, sigma 2.2 px).
 */
export function smooth(m: Mask, strength: number): Mask {
  const s = Math.max(0, Math.min(1, strength));
  if (s === 0) return { ...m, d: m.d.slice() };
  const r = s < 0.34 ? 1 : 2;
  const closed = morph(morph(m, r, true), r, false);
  const b = blur(closed, 0.4 + s * 1.8);
  const o = newMask(m.w, m.h);
  for (let i = 0; i < o.d.length; i++) o.d[i] = b[i] >= 0.5 ? 1 : 0;
  return o;
}

/** Pixels that are ink only in `after` (added) and only in `before` (removed). */
export function diff(before: Mask, after: Mask): { added: number[]; removed: number[] } {
  const added: number[] = [], removed: number[] = [];
  for (let i = 0; i < before.d.length; i++) {
    if (!before.d[i] && after.d[i]) added.push(i);
    else if (before.d[i] && !after.d[i]) removed.push(i);
  }
  return { added, removed };
}

/** The boundaries of the ink as closed loops of points (marching squares, half-pixel accurate). */
export function contours(m: Mask): [number, number][][] {
  // Each cell corner is a pixel centre; an edge crossing sits on the midpoint between a set and an unset corner.
  const key = (x: number, y: number) => `${x},${y}`;
  const next = new Map<string, [number, number]>();   // directed segments keyed by their start
  const seg = (a: [number, number], b: [number, number]) => next.set(key(a[0] * 2, a[1] * 2), b);
  for (let y = -1; y < m.h; y++) for (let x = -1; x < m.w; x++) {
    const tl = at(m, x, y), tr = at(m, x + 1, y), br = at(m, x + 1, y + 1), bl = at(m, x, y + 1);
    const c = (tl ? 8 : 0) | (tr ? 4 : 0) | (br ? 2 : 0) | (bl ? 1 : 0);
    const T: [number, number] = [x + 0.5, y], R: [number, number] = [x + 1, y + 0.5], B: [number, number] = [x + 0.5, y + 1], L: [number, number] = [x, y + 0.5];
    // ink stays on the left of each directed segment
    switch (c) {
      case 1: seg(B, L); break; case 2: seg(R, B); break; case 3: seg(R, L); break; case 4: seg(T, R); break;
      case 5: seg(T, L); seg(B, R); break; case 6: seg(T, B); break; case 7: seg(T, L); break;
      case 8: seg(L, T); break; case 9: seg(B, T); break; case 10: seg(L, B); seg(R, T); break; case 11: seg(R, T); break;
      case 12: seg(L, R); break; case 13: seg(B, R); break; case 14: seg(L, B); break; default: break;
    }
  }
  const loops: [number, number][][] = [];
  for (const startKey of [...next.keys()]) {
    if (!next.has(startKey)) continue;
    const loop: [number, number][] = [];
    let k = startKey;
    while (next.has(k)) {
      const to = next.get(k)!;
      const [kx, ky] = k.split(',').map(Number);
      loop.push([kx / 2 + 0.5, ky / 2 + 0.5]);   // +0.5: pixel centres to pixel-space corners
      next.delete(k);
      k = key(to[0] * 2, to[1] * 2);
      if (k === startKey) break;
    }
    if (loop.length > 2) loops.push(loop);
  }
  return loops;
}

/** A loop is closed when stitching returned to its start; smooth contours have no repeated points. */
export const loopArea = (l: [number, number][]) => l.reduce((s, p, i) => { const q = l[(i + 1) % l.length]; return s + (p[0] * q[1] - q[0] * p[1]) / 2; }, 0);

/** An SVG path (even-odd) of the contours in viewBox units: `k` units per pixel, offset by the viewBox origin. Corners are rounded with quadratic curves. */
export function contoursPath(loops: [number, number][][], k: number, ox: number, oy: number): string {
  const P = (p: [number, number]) => [ox + p[0] * k, oy + p[1] * k].map((v) => Math.round(v * 100) / 100);
  const out: string[] = [];
  for (const l of loops) {
    // Thin the staircase (drop collinear points), then draw through midpoints.
    const pts = l.filter((p, i) => { const a = l[(i + l.length - 1) % l.length], b = l[(i + 1) % l.length]; return (b[0] - p[0]) * (p[1] - a[1]) !== (b[1] - p[1]) * (p[0] - a[0]); });
    if (pts.length < 3) continue;
    const mid = (a: [number, number], b: [number, number]): [number, number] => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    const s = P(mid(pts[pts.length - 1], pts[0]));
    let d = `M${s[0]} ${s[1]}`;
    pts.forEach((p, i) => { const q = P(p), e = P(mid(p, pts[(i + 1) % pts.length])); d += `Q${q[0]} ${q[1]} ${e[0]} ${e[1]}`; });
    out.push(d + 'Z');
  }
  return out.join('');
}
