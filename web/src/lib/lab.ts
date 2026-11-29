/** Symbol Lab: pure helpers for layers, snapping, history and export. */
import type { Provenance } from './provenance';

export interface Anchor { name: string; x: number; y: number }
export interface SymbolItem {
  id: string; key: string; name: string; svg: string; anchors: Anchor[]; tags: string[]; source: string | null;
  /** Ink box in viewBox units [x0, y0, x1, y1], for zoomed palette thumbnails. */
  bbox?: [number, number, number, number] | null;
  /** Where the image comes from and how it is dated; absent means undated and unverified. */
  provenance?: Provenance | null;
}

/** A Map whose values are computed on first read, so 5,000 symbols are not all encoded up front. */
export class LazyMap extends Map<string, string> {
  constructor(private src: Map<string, SymbolItem>, private make: (i: SymbolItem) => string) { super(); }
  override get(k: string): string | undefined {
    let v = super.get(k);
    if (v === undefined) {
      const i = this.src.get(k);
      if (i) { v = this.make(i); super.set(k, v); }
    }
    return v;
  }
}

export type ViewBox = [number, number, number, number];

/** Rough ink bounds [x0, y0, x1, y1] of an SVG's shapes (paths, rects, circles, polygons); transforms are ignored. */
export function inkBBox(svg: string): [number, number, number, number] | null {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  const add = (x: number, y: number) => {
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    if (x < x0) x0 = x; if (x > x1) x1 = x; if (y < y0) y0 = y; if (y > y1) y1 = y;
  };
  const attr = (tag: string, name: string) => {
    const m = new RegExp(`\\s${name}\\s*=\\s*["']([^"']*)["']`).exec(tag);
    return m ? m[1] : null;
  };
  const num = (tag: string, name: string) => Number(attr(tag, name) ?? 0) || 0;
  for (const m of svg.matchAll(/<(path|rect|circle|ellipse|polygon|polyline|line)\b[^>]*>/g)) {
    const tag = m[0], kind = m[1];
    if (kind === 'path') {
      const d = attr(tag, 'd');
      if (d) pathPoints(d, add);
    } else if (kind === 'rect') {
      const x = num(tag, 'x'), y = num(tag, 'y');
      add(x, y); add(x + num(tag, 'width'), y + num(tag, 'height'));
    } else if (kind === 'circle' || kind === 'ellipse') {
      const cx = num(tag, 'cx'), cy = num(tag, 'cy');
      const rx = kind === 'circle' ? num(tag, 'r') : num(tag, 'rx'), ry = kind === 'circle' ? rx : num(tag, 'ry');
      add(cx - rx, cy - ry); add(cx + rx, cy + ry);
    } else if (kind === 'line') {
      add(num(tag, 'x1'), num(tag, 'y1')); add(num(tag, 'x2'), num(tag, 'y2'));
    } else {
      const n = (attr(tag, 'points') ?? '').match(/-?\d*\.?\d+(?:e[-+]?\d+)?/gi)?.map(Number) ?? [];
      for (let i = 0; i + 1 < n.length; i += 2) add(n[i], n[i + 1]);
    }
  }
  return x1 >= x0 && y1 >= y0 ? [x0, y0, x1, y1] : null;
}

/** Visit the points of an SVG path (control points included; arcs by end point). */
function pathPoints(d: string, add: (x: number, y: number) => void): void {
  const arity: Record<string, number> = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7, Z: 0 };
  let cx = 0, cy = 0, sx = 0, sy = 0;
  for (const seg of d.matchAll(/([MLHVCSQTAZmlhvcsqtaz])([^MLHVCSQTAZmlhvcsqtaz]*)/g)) {
    const cmd = seg[1], up = cmd.toUpperCase(), rel = cmd !== up;
    const a = (seg[2].match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi) ?? []).map(Number);
    if (up === 'Z') { cx = sx; cy = sy; continue; }
    const k = arity[up];
    for (let i = 0; i + k <= a.length; i += k) {
      const v = a.slice(i, i + k);
      const ox = rel ? cx : 0, oy = rel ? cy : 0;
      if (up === 'H') cx = v[0] + ox;
      else if (up === 'V') cy = v[0] + oy;
      else if (up === 'A') { cx = v[5] + ox; cy = v[6] + oy; }
      else {
        for (let j = 0; j + 1 < k; j += 2) add(v[j] + ox, v[j + 1] + oy);
        cx = v[k - 2] + ox; cy = v[k - 1] + oy;
      }
      add(cx, cy);
      if (up === 'M') { sx = cx; sy = cy; }
    }
  }
}

/** The SVG with a new viewBox (fixed width/height dropped so it scales to its box). */
export function retargetSvg(svg: string, vb: ViewBox): string {
  const box = vb.map((v) => Math.round(v * 100) / 100).join(' ');
  return svg.replace(/<svg\b[^>]*>/, (tag) => {
    let t = tag.replace(/\sviewBox\s*=\s*["'][^"']*["']/, '').replace(/\s(?:width|height)\s*=\s*["'][^"']*["']/g, '');
    t = t.replace(/^<svg\b/, `<svg viewBox="${box}"`);
    return t;
  });
}

/** A frame around the ink with a margin (fraction of the larger side); the current viewBox when there is no ink. */
export function workFrame(svg: string, margin = 0.12): ViewBox {
  const b = inkBBox(svg);
  if (!b) return viewBoxOf(svg) ?? [0, 0, 100, 100];
  const w = Math.max(b[2] - b[0], 1), h = Math.max(b[3] - b[1], 1), pad = Math.max(w, h) * margin;
  return [b[0] - pad, b[1] - pad, w + 2 * pad, h + 2 * pad];
}

/** Effective ink bounding box [x0, y0, x1, y1]: explicit it.bbox when present, else actual SVG path ink bounds. */
export function effectiveBBox(it: Pick<SymbolItem, 'svg' | 'bbox'>): [number, number, number, number] | null {
  if (it.bbox && it.bbox.length === 4 && it.bbox[2] > it.bbox[0] && it.bbox[3] > it.bbox[1]) return it.bbox;
  const ib = inkBBox(it.svg);
  return ib && ib[2] > ib[0] && ib[3] > ib[1] ? ib : null;
}

/**
 * Ensure the SVG's viewBox encloses all ink (some v3 glyphs have paths extending outside 0 0 1600 3550).
 * Keeps the original coordinate origin/scale when ink already fits inside viewBox.
 */
export function safeCanvasSvg(it: Pick<SymbolItem, 'svg' | 'bbox'>, pad = 0.06): string {
  const vb = viewBoxOf(it.svg);
  const ib = inkBBox(it.svg);
  const b = ib && ib[2] > ib[0] && ib[3] > ib[1] ? ib : effectiveBBox(it);
  if (!vb || !b) return it.svg;
  const vx0 = vb[0], vy0 = vb[1], vx1 = vb[0] + vb[2], vy1 = vb[1] + vb[3];
  if (b[0] >= vx0 && b[1] >= vy0 && b[2] <= vx1 && b[3] <= vy1) return it.svg;
  const w = Math.max(b[2] - b[0], 1), h = Math.max(b[3] - b[1], 1);
  const px = w * pad, py = h * pad;
  const ux0 = Math.min(vx0, b[0] - px), uy0 = Math.min(vy0, b[1] - py);
  const ux1 = Math.max(vx1, b[2] + px), uy1 = Math.max(vy1, b[3] + py);
  return retargetSvg(it.svg, [ux0, uy0, ux1 - ux0, uy1 - uy0]);
}

/** Normalize a symbol's SVG viewBox tightly to its ink bounding box plus margin. */
export function normalizeSymbolSvg(svg: string, margin = 0.12): { svg: string; bbox: [number, number, number, number] | null } {
  const bbox = inkBBox(svg);
  const frame = workFrame(svg, margin);
  return { svg: retargetSvg(svg, frame), bbox };
}

/** Expand (factor > 0) or tighten (factor < 0, clamped to ink bounds) a symbol's viewBox frame. */
export function padSymbolFrame(svg: string, factor = 0.25): string {
  const vb = viewBoxOf(svg) ?? workFrame(svg, 0.12);
  const b = inkBBox(svg);
  const dx = vb[2] * factor * 0.5, dy = vb[3] * factor * 0.5;
  let x0 = vb[0] - dx, y0 = vb[1] - dy, x1 = vb[0] + vb[2] + dx, y1 = vb[1] + vb[3] + dy;
  if (b) {
    const minPad = 2;
    x0 = Math.min(x0, b[0] - minPad); y0 = Math.min(y0, b[1] - minPad);
    x1 = Math.max(x1, b[2] + minPad); y1 = Math.max(y1, b[3] + minPad);
  }
  if (x1 - x0 < 4 || y1 - y0 < 4) return svg;
  return retargetSvg(svg, [x0, y0, x1 - x0, y1 - y0] as ViewBox);
}

/** The SVG zoomed to its ink box (with a margin) for a palette thumbnail; the canvas uses the full frame. */
export function thumbSvg(it: Pick<SymbolItem, 'svg' | 'bbox'>, pad = 0.12): string {
  const b = effectiveBBox(it);
  if (!b) return it.svg;
  const w = Math.max(b[2] - b[0], 1), h = Math.max(b[3] - b[1], 1), side = Math.max(w, h) * (1 + 2 * pad);
  const vb = [b[0] + w / 2 - side / 2, b[1] + h / 2 - side / 2, side, side].map((v) => Math.round(v * 100) / 100).join(' ');
  return it.svg.replace(/viewBox\s*=\s*["'][^"']*["']/, `viewBox="${vb}"`).replace(/(<svg[^>]*?)\s(width|height)\s*=\s*["'][^"']*["']/g, '$1').replace(/(<svg[^>]*?)\s(width|height)\s*=\s*["'][^"']*["']/g, '$1');
}
export interface SymbolSet { id: string; name: string; description: string; items: SymbolItem[]; /** An older release, kept but hidden unless "Show archived" is on. */ archived?: boolean }
export interface Layer {
  symbol: string; x: number; y: number; scale: number; rotation: number;
  flip_x: boolean; flip_y: boolean; opacity: number; color: string | null; group: string | null; hidden: boolean;
}
export interface Crop { page: string; x: number; y: number; w: number; h: number; opacity: number; mode: 'under' | 'beside' }
export interface Composition { name: string; notes: string; layers: Layer[]; crop: Crop | null }

/** Canvas units; a symbol is drawn BASE units tall at scale 1. */
export const CANVAS = 1000;
export const BASE = 200;
/** Largest layer scale (glyphs traced in a shared frame need a large one to fill the canvas). */
export const MAX_SCALE = 80;

export const newLayer = (symbol: string, x = CANVAS / 2, y = CANVAS / 2): Layer => ({
  symbol, x, y, scale: 1, rotation: 0, flip_x: false, flip_y: false, opacity: 1, color: null, group: null, hidden: false,
});

/** viewBox width/height of an SVG text (1:1 if none). */
export function aspect(svg: string): number {
  const m = /viewBox\s*=\s*["']\s*[-\d.eE]+[\s,]+[-\d.eE]+[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)/.exec(svg);
  const w = m ? Number(m[1]) : 1, h = m ? Number(m[2]) : 1;
  return w > 0 && h > 0 ? w / h : 1;
}

/** Drawn size (w, h) of a symbol at scale 1. */
export function baseSize(svg: string): { w: number; h: number } {
  const a = aspect(svg);
  return a >= 1 ? { w: BASE, h: BASE / a } : { w: BASE * a, h: BASE };
}

/** An SVG as an image URL (drawn as an image, so nothing in it can run). */
export const svgUrl = (svg: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

export function transform(l: Layer): string {
  return `translate(${l.x} ${l.y}) rotate(${l.rotation}) scale(${l.scale * (l.flip_x ? -1 : 1)} ${l.scale * (l.flip_y ? -1 : 1)})`;
}

/** A point in a layer's own (untransformed) units, in canvas units: what `transform(l)` does to it. */
export function localToCanvas(l: Layer, p: { x: number; y: number }): { x: number; y: number } {
  const sx = p.x * l.scale * (l.flip_x ? -1 : 1), sy = p.y * l.scale * (l.flip_y ? -1 : 1);
  const r = (l.rotation * Math.PI) / 180, c = Math.cos(r), s = Math.sin(r);
  return { x: l.x + sx * c - sy * s, y: l.y + sx * s + sy * c };
}

/** Canvas position of an anchor (fractions of the symbol box) on a layer. */
export function anchorPoint(l: Layer, a: Anchor, size: { w: number; h: number }): { x: number; y: number } {
  let dx = (a.x - 0.5) * size.w * l.scale, dy = (a.y - 0.5) * size.h * l.scale;
  if (l.flip_x) dx = -dx;
  if (l.flip_y) dy = -dy;
  const r = (l.rotation * Math.PI) / 180;
  return { x: l.x + dx * Math.cos(r) - dy * Math.sin(r), y: l.y + dx * Math.sin(r) + dy * Math.cos(r) };
}

/**
 * The move that puts one of `moving`'s anchors exactly on the nearest anchor of another layer,
 * if any pair is within `radius` canvas units; else null.
 */
export function snap(
  layers: Layer[], index: number, items: Map<string, SymbolItem>, radius = 14,
): { dx: number; dy: number } | null {
  const me = layers[index];
  const mine = items.get(me.symbol);
  if (!mine?.anchors.length) return null;
  const size = (s: SymbolItem) => baseSize(safeCanvasSvg(s));
  let best: { d: number; dx: number; dy: number } | null = null;
  layers.forEach((other, j) => {
    if (j === index || other.hidden || (me.group && other.group === me.group)) return;
    const o = items.get(other.symbol);
    if (!o?.anchors.length) return;
    for (const a of mine.anchors) {
      const p = anchorPoint(me, a, size(mine));
      for (const b of o.anchors) {
        const q = anchorPoint(other, b, size(o));
        const d = Math.hypot(q.x - p.x, q.y - p.y);
        if (d <= radius && (!best || d < best.d)) best = { d, dx: q.x - p.x, dy: q.y - p.y };
      }
    }
  });
  return best ? { dx: (best as { dx: number }).dx, dy: (best as { dy: number }).dy } : null;
}

/** Undo/redo over snapshots of the layer list. */
export class History<T> {
  private past: string[] = [];
  private future: string[] = [];
  constructor(private limit = 100) {}
  push(state: T) { this.past.push(JSON.stringify(state)); if (this.past.length > this.limit) this.past.shift(); this.future = []; }
  undo(current: T): T | null {
    const prev = this.past.pop();
    if (prev === undefined) return null;
    this.future.push(JSON.stringify(current));
    return JSON.parse(prev);
  }
  redo(current: T): T | null {
    const next = this.future.pop();
    if (next === undefined) return null;
    this.past.push(JSON.stringify(current));
    return JSON.parse(next);
  }
  get canUndo() { return this.past.length > 0; }
  get canRedo() { return this.future.length > 0; }
}

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

export interface CropBgExport {
  /** Base64 or data-URL image of the rendered 1000x1000 manuscript crop square. */
  dataUrl: string;
  opacity: number;
  mode?: 'under' | 'beside';
}

/**
 * A standalone SVG of the composition's visible layers, cropped to their bounds (+ margin),
 * or framed to the full 1000x1000 canvas (or 2000x1000 side-by-side) when a manuscript crop background `bg` is included.
 * Symbols are embedded as data-URL images; a layer colour becomes an alpha mask filled with it.
 */
export function compositionSvg(
  layers: Layer[],
  items: Map<string, SymbolItem>,
  margin = 20,
  bg: CropBgExport | null = null,
): string {
  const shown = layers.filter((l) => !l.hidden && items.has(l.symbol));
  if (!shown.length && !bg) return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>`;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  const body = shown.map((l, i) => {
    const it = items.get(l.symbol)!;
    const safe = safeCanvasSvg(it);
    const s = baseSize(safe);
    for (const [fx, fy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
      const p = anchorPoint(l, { name: '', x: fx, y: fy }, s);
      x0 = Math.min(x0, p.x); y0 = Math.min(y0, p.y); x1 = Math.max(x1, p.x); y1 = Math.max(y1, p.y);
    }
    const img = `<image href="${esc(svgUrl(safe))}" x="${-s.w / 2}" y="${-s.h / 2}" width="${s.w}" height="${s.h}"/>`;
    const inner = l.color
      ? `<mask id="c${i}" mask-type="alpha" style="mask-type:alpha">${img}</mask><rect x="${-s.w / 2}" y="${-s.h / 2}" width="${s.w}" height="${s.h}" fill="${esc(l.color)}" mask="url(#c${i})"/>`
      : img;
    return `<g transform="${transform(l)}" opacity="${l.opacity}">${inner}</g>`;
  });
  if (bg && bg.dataUrl) {
    if (bg.mode === 'beside') {
      return (
        `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CANVAS * 2} ${CANVAS}">` +
        `<rect width="${CANVAS}" height="${CANVAS}" fill="#000"/>` +
        `<image href="${esc(bg.dataUrl)}" x="0" y="0" width="${CANVAS}" height="${CANVAS}"/>` +
        `<g transform="translate(${CANVAS} 0)">` +
        `<rect width="${CANVAS}" height="${CANVAS}" fill="#fbf7ec"/>` +
        `${body.join('')}</g></svg>`
      );
    }
    return (
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CANVAS} ${CANVAS}">` +
      `<rect width="${CANVAS}" height="${CANVAS}" fill="#fbf7ec"/>` +
      `<image href="${esc(bg.dataUrl)}" x="0" y="0" width="${CANVAS}" height="${CANVAS}" opacity="${bg.opacity}"/>` +
      `${body.join('')}</svg>`
    );
  }
  const vb = [x0 - margin, y0 - margin, x1 - x0 + 2 * margin, y1 - y0 + 2 * margin].map((v) => Math.round(v * 100) / 100);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb.join(' ')}">${body.join('')}</svg>`;
}

/** "My Try!" -> "my-try" (a record key), with a suffix if taken. */
export function slugKey(name: string, taken: string[] = []): string {
  const base = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 60) || 'composition';
  let k = base, n = 2;
  while (taken.includes(k)) k = `${base}-${n++}`;
  return k;
}

/** One term of a Symbol Lab equation. */
export interface Term {
  kind: 'symbol' | 'composition' | 'crop' | 'empty';
  ref: string | null;
  crop: Crop | null;
  scale: number; rotation: number; flip_x: boolean; flip_y: boolean; opacity: number; dx: number; dy: number;
  /** Drawing order in the preview (higher on top). */
  z: number;
  /** Human-readable copies written at save time. */
  label?: string | null; set_name?: string | null; date?: string | null;
}
export type Op = '+' | '→';
export interface Equation { name: string; notes: string; left: Term[]; ops: Op[]; result: Term | null; overlay_opacity: number }

export const emptyTerm = (): Term => ({ kind: 'empty', ref: null, crop: null, scale: 1, rotation: 0, flip_x: false, flip_y: false, opacity: 1, dx: 0, dy: 0, z: 0 });

/** The previewed terms in drawing order (by z, then position). */
export function stageOrder(eq: Pick<Equation, 'left' | 'ops'>): number[] {
  return lastStage(eq).sort((a, b) => (eq.left[a].z ?? 0) - (eq.left[b].z ?? 0) || a - b);
}

/** Move term `i` in the drawing order ('up' one, 'down' one, to 'front' or 'back'); rewrites z of the stage. */
export function restack(eq: Equation, i: number, dir: 'up' | 'down' | 'front' | 'back'): Equation {
  const order = stageOrder(eq);
  const at = order.indexOf(i);
  if (at < 0) return eq;
  order.splice(at, 1);
  const to = dir === 'front' ? order.length : dir === 'back' ? 0 : dir === 'up' ? Math.min(order.length, at + 1) : Math.max(0, at - 1);
  order.splice(to, 0, i);
  const left = eq.left.map((t, j) => (order.includes(j) ? { ...t, z: order.indexOf(j) } : t));
  return { ...eq, left };
}

/** The terms the preview layers: those after the last "→" (the current stage of a sequence). */
export function lastStage(eq: Pick<Equation, 'left' | 'ops'>): number[] {
  const last = eq.ops.lastIndexOf('→');
  return eq.left.map((_, i) => i).filter((i) => i > last);
}

/** Add a slot at the end (with a "+" before it). */
export function addSlot(eq: Equation): Equation {
  return { ...eq, left: [...eq.left, emptyTerm()], ops: [...eq.ops, '+'] };
}

/** Remove left slot `i` with the operator before it (or after it, for the first). Keeps at least one. */
export function removeSlot(eq: Equation, i: number): Equation {
  if (eq.left.length <= 1) return { ...eq, left: [emptyTerm()], ops: [] };
  const left = eq.left.filter((_, j) => j !== i);
  const ops = [...eq.ops];
  ops.splice(i === 0 ? 0 : i - 1, 1);
  return { ...eq, left, ops };
}

/** A term as a layer centred in the CANVAS frame (for drawing and snapping). */
export const termLayer = (t: Term, key: string): Layer => ({
  ...newLayer(key, CANVAS / 2 + t.dx, CANVAS / 2 + t.dy), scale: t.scale, rotation: t.rotation, flip_x: t.flip_x, flip_y: t.flip_y, opacity: t.opacity,
});

// ---- ink boxes, placement and pivots (glyphs in a shared frame are small within it)

/** The viewBox of an SVG text as [x, y, w, h], or null. */
export function viewBoxOf(svg: string): [number, number, number, number] | null {
  const m = /viewBox\s*=\s*["']\s*([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)/.exec(svg);
  if (!m) return null;
  const v = m.slice(1, 5).map(Number) as [number, number, number, number];
  return v[2] > 0 && v[3] > 0 ? v : null;
}

/** The ink box as fractions of the symbol's frame [x0, y0, x1, y1]; the whole frame without a bbox. */
export function inkFrac(it: Pick<SymbolItem, 'svg' | 'bbox'>): [number, number, number, number] {
  const safe = safeCanvasSvg(it);
  const vb = viewBoxOf(safe), b = effectiveBBox(it);
  if (!vb || !b) return [0, 0, 1, 1];
  const f = [(b[0] - vb[0]) / vb[2], (b[1] - vb[1]) / vb[3], (b[2] - vb[0]) / vb[2], (b[3] - vb[1]) / vb[3]];
  const c = f.map((v) => Math.min(1, Math.max(0, v))) as [number, number, number, number];
  return c[2] > c[0] && c[3] > c[1] ? c : [0, 0, 1, 1];
}

/** Ink box of a symbol in layer-local units (centred frame, before the layer's transform): [x, y, w, h]. */
export function inkLocal(it: Pick<SymbolItem, 'svg' | 'bbox'>): [number, number, number, number] {
  const s = baseSize(safeCanvasSvg(it)), f = inkFrac(it);
  return [(f[0] - 0.5) * s.w, (f[1] - 0.5) * s.h, (f[2] - f[0]) * s.w, (f[3] - f[1]) * s.h];
}

/** Canvas position of the ink centre of a layer. */
export function inkCentre(l: Layer, it: Pick<SymbolItem, 'svg' | 'bbox'>): { x: number; y: number } {
  const f = inkFrac(it);
  return anchorPoint(l, { name: '', x: (f[0] + f[2]) / 2, y: (f[1] + f[3]) / 2 }, baseSize(safeCanvasSvg(it)));
}

/**
 * `after` moved so its ink centre sits where `before`'s was (plus an optional shift): scaling
 * and turning then happen about the visible mark, not about the middle of a mostly empty frame.
 */
export function keepPivot(before: Layer, after: Layer, it: Pick<SymbolItem, 'svg' | 'bbox'>, shift = { x: 0, y: 0 }): Layer {
  const p0 = inkCentre(before, it), p1 = inkCentre(after, it);
  return { ...after, x: after.x + p0.x - p1.x + shift.x, y: after.y + p0.y - p1.y + shift.y };
}

/**
 * A new layer for `it`. If the canvas already holds a symbol drawn in the same frame (same viewBox,
 * e.g. glyph parts traced together), the new one copies that layer's position and scale so the
 * parts line up as traced. Otherwise it is scaled so its ink is about `target` canvas units across,
 * with the ink centred on `at`.
 */
export function placeNew(it: SymbolItem, layers: Layer[], items: Map<string, SymbolItem>, at = { x: CANVAS / 2, y: CANVAS / 2 }, target = 300): Layer {
  const vb = viewBoxOf(it.svg)?.join(' ');
  const mate = vb ? [...layers].reverse().find((l) => !l.hidden && viewBoxOf(items.get(l.symbol)?.svg ?? '')?.join(' ') === vb && items.get(l.symbol)?.bbox) : undefined;
  if (mate && it.bbox) return { ...newLayer(it.key, mate.x, mate.y), scale: mate.scale, rotation: mate.rotation, flip_x: mate.flip_x, flip_y: mate.flip_y };
  const b = effectiveBBox(it);
  const ink = inkLocal(it);
  const scale = b ? Math.min(MAX_SCALE, Math.max(0.2, target / Math.max(ink[2], ink[3], 1))) : 1;
  const l = { ...newLayer(it.key, at.x, at.y), scale };
  const c = inkCentre(l, it);
  return { ...l, x: l.x + at.x - c.x, y: l.y + at.y - c.y };
}
