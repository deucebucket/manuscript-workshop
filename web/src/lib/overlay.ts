/** Overlay layers: per-page vector drawings (polylines with a width) in the image's pixel frame. */
export interface OverlayItem {
  id: string; class: string;
  /** x0, y0, w0, x1, y1, w1, ... in layer pixels. */
  pts: number[];
  info?: Record<string, string | number | boolean>;
}
export interface OverlayMeta {
  layer: string; label: string; items: number; width: number; height: number; version: number; author: string;
  /** A layer too big for one record is stored as `<layer>`, `<layer>.part2`, ...: all its record names, in order. */
  parts?: string[];
}

const PART = /^(.+)\.part([0-9]+)$/;

/**
 * One entry per drawn layer: `<layer>.partN` records join their `<layer>` (items summed, a version
 * that changes when any part changes). A part whose first record is missing stands on its own.
 */
export function groupParts(metas: OverlayMeta[]): OverlayMeta[] {
  const base = new Map(metas.filter((x) => !PART.test(x.layer)).map((x) => [x.layer, { ...x, parts: [x.layer] }]));
  const extra = new Map<string, OverlayMeta[]>();
  const out: OverlayMeta[] = [];
  for (const x of metas) {
    const mt = PART.exec(x.layer);
    if (mt && base.has(mt[1])) extra.set(mt[1], [...(extra.get(mt[1]) ?? []), x]);
    else if (mt) out.push({ ...x, parts: [x.layer] });
  }
  for (const [name, b] of base) {
    const more = (extra.get(name) ?? []).sort((p, q) => Number(PART.exec(p.layer)![2]) - Number(PART.exec(q.layer)![2]));
    let version = b.version;
    for (const p of more) version = (version * 1009 + p.version) % 2147483647;
    out.push({ ...b, items: b.items + more.reduce((n, p) => n + p.items, 0), version, parts: [name, ...more.map((p) => p.layer)] });
  }
  const order = new Map(metas.map((x, i) => [x.layer, i]));
  return out.sort((p, q) => (order.get(p.layer) ?? 0) - (order.get(q.layer) ?? 0));
}

/** The parts of one layer drawn as one: the first part's frame, legend and styles, every part's items. */
export function mergeParts(parts: OverlayData[], version: number): OverlayData {
  const [first, ...rest] = parts;
  const styles = { ...Object.assign({}, ...rest.map((p) => p.styles)), ...first.styles };
  const partOf: Record<string, [string, number]> = {};
  for (const p of parts) for (const it of p.items) partOf[it.id] = [p.layer, p.version];
  return { ...first, styles, version, items: parts.flatMap((p) => p.items), partOf };
}
export interface OverlayData {
  layer: string; label: string; width: number; height: number; legend: string;
  styles: Record<string, string>; items: OverlayItem[]; version: number;
  /** A layer drawn from parts: item id -> the part record it is stored in and that record's version. */
  partOf?: Record<string, [string, number]>;
}
/** Per-layer display state, kept in localStorage. */
export interface OverlayPref { on: boolean; opacity: number }

export const DEFAULT_COLOUR = '#e8b04b';
const COLOUR_NAMES = new Set(['black', 'white', 'red', 'green', 'blue', 'magenta', 'cyan', 'yellow', 'orange', 'purple', 'gray', 'grey', 'brown', 'pink']);
const HEX = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
const FUNC = /^(?:rgb|rgba|hsl|hsla)\([0-9 ,.%/]{1,40}\)$/i;

/** Strict colour grammar (same as the server): #hex, a short list of names, or rgb()/hsl() of plain numbers. */
export function isSafeColour(c: string): boolean {
  return HEX.test(c) || COLOUR_NAMES.has(c.toLowerCase()) || FUNC.test(c);
}

/** A colour that is safe to write into an SVG attribute, else the default. */
export function safeColour(c: string | undefined): string {
  return c && isSafeColour(c) ? c : DEFAULT_COLOUR;
}

/** Mean stroke width over the points of an item (at least 1 px). */
export function meanWidth(pts: number[]): number {
  let s = 0, n = 0;
  for (let i = 2; i < pts.length; i += 3) { s += pts[i]; n++; }
  return Math.max(1, n ? s / n : 1);
}

/** Opacity of the fill of an item that asks for one (`info.fill: true`). */
export const FILL_OPACITY = 0.12;
/** An item that asks to be tapped anywhere inside its closed outline (info `fill: true`). */
export const isFilled = (it: OverlayItem): boolean => it.info?.fill === true;

/**
 * SVG markup for all items: one `<path>` per item, grouped by class so the colour is set once.
 * Items with `info.fill: true` also get a faint fill of the class colour, drawn first so every outline stays on top.
 */
export function buildItemsSvg(items: OverlayItem[], styles: Record<string, string>): string {
  const byClass = new Map<string, string[]>();
  const fills = new Map<string, string[]>();
  for (const it of items) {
    let d = '';
    for (let i = 0; i + 2 < it.pts.length; i += 3) d += (i ? 'L' : 'M') + it.pts[i] + ' ' + it.pts[i + 1];
    const path = `<path d="${d}" stroke-width="${meanWidth(it.pts).toFixed(1)}"/>`;
    const list = byClass.get(it.class);
    if (list) list.push(path); else byClass.set(it.class, [path]);
    if (isFilled(it)) {
      const f = fills.get(it.class);
      const fp = `<path d="${d}Z"/>`;
      if (f) f.push(fp); else fills.set(it.class, [fp]);
    }
  }
  let out = '';
  for (const [cls, paths] of fills) out += `<g stroke="none" fill="${safeColour(styles[cls])}" fill-opacity="${FILL_OPACITY}">${paths.join('')}</g>`;
  for (const [cls, paths] of byClass) out += `<g stroke="${safeColour(styles[cls])}">${paths.join('')}</g>`;
  return out;
}

/** Path data of one item (for the highlight). */
export function itemPath(it: OverlayItem): string {
  let d = '';
  for (let i = 0; i + 2 < it.pts.length; i += 3) d += (i ? 'L' : 'M') + it.pts[i] + ' ' + it.pts[i + 1];
  return d;
}

/** Bounding boxes of the items, for fast hit tests (x0, y0, x1, y1 per item, padded by half the width). */
export function buildIndex(items: OverlayItem[]): Float32Array {
  const bb = new Float32Array(items.length * 4);
  items.forEach((it, k) => {
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (let i = 0; i + 2 < it.pts.length; i += 3) {
      const r = it.pts[i + 2] / 2;
      x0 = Math.min(x0, it.pts[i] - r); x1 = Math.max(x1, it.pts[i] + r);
      y0 = Math.min(y0, it.pts[i + 1] - r); y1 = Math.max(y1, it.pts[i + 1] + r);
    }
    bb.set([x0, y0, x1, y1], k * 4);
  });
  return bb;
}

function segDist(px: number, py: number, ax: number, ay: number, bx: number, by: number): number {
  const dx = bx - ax, dy = by - ay;
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / len2));
  return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
}

/** Is (x, y) inside the polygon of `pts` (x,y,w triples; the ring closes itself)? Even-odd rule. */
export function pointInPolygon(pts: number[], x: number, y: number): boolean {
  let inside = false;
  const n = Math.floor(pts.length / 3);
  for (let i = 0, j = n - 1; i < n; j = i++) {
    const xi = pts[i * 3], yi = pts[i * 3 + 1], xj = pts[j * 3], yj = pts[j * 3 + 1];
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

/** Absolute area of the polygon of `pts` (shoelace). */
export function polygonArea(pts: number[]): number {
  let a = 0;
  const n = Math.floor(pts.length / 3);
  for (let i = 0, j = n - 1; i < n; j = i++) a += pts[j * 3] * pts[i * 3 + 1] - pts[i * 3] * pts[j * 3 + 1];
  return Math.abs(a) / 2;
}

/**
 * Index of the item hit at (x, y) (layer pixels), or -1.
 * A stroke is hit when the point is within its half-width plus `tol` (the nearest wins; later items win ties,
 * they are drawn on top). An item with `info.fill: true` is also hit anywhere inside its closed ring; of several
 * such items the smallest polygon wins. A tap on a stroke of a plain item beats a tap inside a filled one.
 */
export function hitTest(items: OverlayItem[], bb: Float32Array, x: number, y: number, tol: number): number {
  let best = -1, bestD = Infinity;
  let fillBest = -1, fillArea = Infinity;
  for (let k = 0; k < items.length; k++) {
    if (x < bb[k * 4] - tol || x > bb[k * 4 + 2] + tol || y < bb[k * 4 + 1] - tol || y > bb[k * 4 + 3] + tol) continue;
    const p = items[k].pts;
    const filled = isFilled(items[k]);
    let d = Infinity;
    for (let i = 0; i + 5 < p.length; i += 3) d = Math.min(d, segDist(x, y, p[i], p[i + 1], p[i + 3], p[i + 4]));
    const reach = d - meanWidth(p) / 2; // distance outside the stroke (negative: inside)
    const onStroke = reach <= tol;
    if (filled) {
      if (onStroke || pointInPolygon(p, x, y)) {
        const a = polygonArea(p);
        if (a <= fillArea) { fillBest = k; fillArea = a; }
      }
    } else if (onStroke && reach <= bestD) { best = k; bestD = reach; }
  }
  return best >= 0 ? best : fillBest;
}

/**
 * A reference to a symbol-set item written as "<set>:<item>" in an item's `info.symbol`, as the API keys it:
 * the set id and the item key `<set>:<item id>`. The item part is cleaned the way symbol ids are cleaned when a set is written
 * (runs of characters outside A-Z a-z 0-9 . _ - become "-", trimmed of "-", at most 100), so
 * "drawn_objects:p2_004" is the item `p2_004` of set `drawn_objects`. Null when it is not one.
 */
export function symbolRef(v: unknown): { set: string; id: string; key: string } | null {
  if (typeof v !== 'string') return null;
  const at = v.indexOf(':');
  if (at <= 0) return null;
  const set = v.slice(0, at);
  if (!/^[A-Za-z0-9._-]{1,100}$/.test(set)) return null;
  const id = v.slice(at + 1).replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 100);
  return id ? { set, id, key: `${set}:${id}` } : null;
}

/** The text of the correction note made from a tap on an item. */
export function correctionText(layer: string, id: string, comment: string): string {
  const c = comment.trim();
  return `overlay ${layer} item ${id} marked wrong` + (c ? `\n${c}` : '');
}
export const CORRECTION_TAG = 'overlay-correction';

/** What can be wrong with the ink trace. The id is what the export carries. */
export const CORRECTION_KINDS = [
  { id: 'missing-stroke', label: 'Missing stroke' },
  { id: 'missing-loop', label: 'Missing loop' },
  { id: 'extra-stroke', label: 'Extra stroke (not ink / paint / stain)', needsStroke: true },
  { id: 'wrong-line', label: 'Wrong line', needsStroke: true },
  { id: 'other', label: 'Other' },
] as const;
export type CorrectionKind = (typeof CORRECTION_KINDS)[number]['id'];
export const isCorrectionKind = (k: string): k is CorrectionKind => CORRECTION_KINDS.some((x) => x.id === k);

/** A typed "mark wrong" as the viewer reports it. `stroke` is null when the tap hit no stroke. */
export interface Correction {
  kind: CorrectionKind; layer: string; layerVersion: number | null; stroke: string | null;
  /** Tap point in page pixels (the full-size page image frame the overlays use). */
  px: { x: number; y: number };
  /** Tap point as fractions 0..1 (where the note's marker goes). */
  pt: { x: number; y: number };
  comment: string;
}

/** The structured fields of the note (kept in `fields`, so the export needs no text parsing). */
export function correctionFields(c: Correction): Record<string, string | number | null> {
  return {
    kind: c.kind, stroke: c.stroke, x: Math.round(c.px.x * 10) / 10, y: Math.round(c.px.y * 10) / 10, layer: c.layer,
    ...(c.layerVersion !== null ? { layer_version: c.layerVersion } : {}), comment: c.comment.trim(),
  };
}

/** The whole note for a typed correction: same tag as before, readable text, machine-readable `fields`. */
export function correctionNote(c: Correction, image: string) {
  const label = CORRECTION_KINDS.find((k) => k.id === c.kind)?.label ?? c.kind;
  const what = c.stroke !== null ? ` item ${c.stroke}` : '';
  const cm = c.comment.trim();
  return {
    kind: 'note' as const,
    body: `overlay ${c.layer}${what} marked wrong: ${label}` + (cm ? `\n${cm}` : ''),
    tags: [CORRECTION_TAG],
    region: { image, shape: { type: 'point' as const, x: c.pt.x, y: c.pt.y } },
    fields: correctionFields(c),
  };
}

const prefKey = (layer: string) => `ws-overlay:${layer}`;
export function loadPref(layer: string): OverlayPref {
  try {
    const j = JSON.parse(localStorage.getItem(prefKey(layer)) ?? 'null');
    if (j && typeof j.on === 'boolean' && typeof j.opacity === 'number') return { on: j.on, opacity: Math.min(1, Math.max(0.05, j.opacity)) };
  } catch { /* no storage or bad value */ }
  return { on: false, opacity: 0.8 };
}
export function savePref(layer: string, p: OverlayPref): void {
  try { localStorage.setItem(prefKey(layer), JSON.stringify(p)); } catch { /* private mode */ }
}
