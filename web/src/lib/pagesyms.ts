// Symbols placed on a manuscript page in the reader. Positions are in page-image fractions, so a symbol
// stays on the same spot of the parchment at any zoom, rotation or mirror. Kept per page on this device.

export interface PlacedSymbol {
  id: string;
  key: string;          // symbol key "set:id"
  cx: number;           // centre, fraction of image width
  cy: number;           // centre, fraction of image height
  w: number;            // width, fraction of image width
  rot: number;          // degrees, clockwise
  flip: boolean;        // mirrored left-right
  opacity: number;      // 0.1 .. 1
  color: string | null; // #rrggbb ink colour, or null for the symbol's own ink
}

export const MIN_W = 0.004;
export const MAX_W = 1.5;
const storeKey = (m: string, page: string) => `ws-page-syms:${m}:${page}`;

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const isColour = (c: unknown): c is string => typeof c === 'string' && /^#[0-9a-fA-F]{6}$/.test(c);

/** One stored entry, checked; anything malformed is dropped rather than trusted. */
export function sanitize(x: unknown): PlacedSymbol | null {
  if (!x || typeof x !== 'object') return null;
  const o = x as Record<string, unknown>;
  const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : null);
  const cx = num(o.cx), cy = num(o.cy), w = num(o.w);
  if (typeof o.key !== 'string' || !o.key || cx === null || cy === null || w === null) return null;
  return {
    id: typeof o.id === 'string' && o.id ? o.id : newId(),
    key: o.key,
    cx: clamp(cx, -0.5, 1.5),
    cy: clamp(cy, -0.5, 1.5),
    w: clamp(w, MIN_W, MAX_W),
    rot: (((num(o.rot) ?? 0) % 360) + 360) % 360,
    flip: o.flip === true,
    opacity: clamp(num(o.opacity) ?? 1, 0.1, 1),
    color: isColour(o.color) ? o.color : null,
  };
}

export function loadPlaced(m: string, page: string): PlacedSymbol[] {
  try {
    const raw = localStorage.getItem(storeKey(m, page));
    const arr = raw ? JSON.parse(raw) : [];
    return Array.isArray(arr) ? arr.map(sanitize).filter((p): p is PlacedSymbol => p !== null) : [];
  } catch { return []; }
}

export function savePlaced(m: string, page: string, list: PlacedSymbol[]): void {
  try {
    if (list.length) localStorage.setItem(storeKey(m, page), JSON.stringify(list));
    else localStorage.removeItem(storeKey(m, page));
  } catch { /* no storage */ }
}

export function newId(): string {
  return Math.random().toString(36).slice(2, 10);
}

/** Height as a fraction of image height, from the width fraction and the symbol's aspect (w / h). */
export function heightFrac(p: Pick<PlacedSymbol, 'w'>, aspect: number, imageW: number, imageH: number): number {
  return (p.w * imageW) / Math.max(aspect, 0.05) / Math.max(imageH, 1);
}
