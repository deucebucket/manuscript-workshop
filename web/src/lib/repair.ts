/** Glyph repair: pure helpers for drawing added and erased strokes on a candidate glyph. */
export interface Stroke { mode: 'add' | 'erase'; width: number; points: [number, number][] }
export type ViewBox = [number, number, number, number];

/** The `[x, y, w, h]` of an SVG's viewBox (100x100 when it has none). */
export function viewBoxOf(svg: string): ViewBox {
  const m = /viewBox\s*=\s*["']\s*([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)/.exec(svg);
  const v = m ? m.slice(1, 5).map(Number) : [0, 0, 100, 100];
  return (v.every(Number.isFinite) && v[2] > 0 && v[3] > 0 ? v : [0, 0, 100, 100]) as ViewBox;
}

/**
 * Typical stroke width, in pixels, of an ink mask: twice the area over the perimeter
 * (a bar of width w and length L >> w gives 2wL / 2L = w). `ink` is one 0/1 value per pixel.
 */
export function estimateWidth(ink: ArrayLike<number>, w: number, h: number): number {
  let area = 0, edge = 0;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      if (!ink[y * w + x]) continue;
      area++;
      if (x === 0 || y === 0 || x === w - 1 || y === h - 1 || !ink[y * w + x - 1] || !ink[y * w + x + 1] || !ink[(y - 1) * w + x] || !ink[(y + 1) * w + x]) edge++;
    }
  }
  return edge ? Math.max(1, (2 * area) / edge) : 1;
}

export interface Brush { id: 'S' | 'M' | 'L'; width: number }
/** Small, medium and large brushes in glyph units, the medium one matching the glyph's own stroke. */
export const brushes = (strokeWidth: number): Brush[] => [
  { id: 'S', width: strokeWidth * 0.5 }, { id: 'M', width: strokeWidth }, { id: 'L', width: strokeWidth * 1.8 },
];

/** A touch that looks like a palm: a wide contact area. Pens and mice never are. */
export function isPalm(e: { pointerType: string; width: number; height: number }, limit = 36): boolean {
  return e.pointerType === 'touch' && Math.max(e.width || 0, e.height || 0) > limit;
}

/** Add a point unless it is closer than `minDist` to the last one. */
export function addPoint(points: [number, number][], p: [number, number], minDist: number): boolean {
  const last = points[points.length - 1];
  if (last && Math.hypot(p[0] - last[0], p[1] - last[1]) < minDist) return false;
  points.push(p);
  return true;
}

/** The subset of a 2D canvas context that drawing strokes needs. */
export interface Ctx {
  beginPath(): void; moveTo(x: number, y: number): void; lineTo(x: number, y: number): void; arc(x: number, y: number, r: number, a: number, b: number): void;
  stroke(): void; fill(): void;
  lineWidth: number; lineCap: string; lineJoin: string; strokeStyle: string | CanvasGradient | CanvasPattern; fillStyle: string | CanvasGradient | CanvasPattern;
  globalCompositeOperation: string;
}

/** Draw strokes (glyph units) onto a canvas context scaled `k` pixels per unit from the viewBox origin. */
export function drawStrokes(ctx: Ctx, strokes: Stroke[], vb: ViewBox, k: number): void {
  for (const s of strokes) {
    ctx.globalCompositeOperation = s.mode === 'erase' ? 'destination-out' : 'source-over';
    ctx.strokeStyle = ctx.fillStyle = '#000';
    ctx.lineWidth = s.width * k; ctx.lineCap = 'round'; ctx.lineJoin = 'round';
    const px = (p: [number, number]): [number, number] => [(p[0] - vb[0]) * k, (p[1] - vb[1]) * k];
    ctx.beginPath();
    if (s.points.length === 1) {
      const [x, y] = px(s.points[0]);
      ctx.arc(x, y, (s.width * k) / 2, 0, Math.PI * 2); ctx.fill();
    } else {
      s.points.forEach((p, i) => { const [x, y] = px(p); if (i) ctx.lineTo(x, y); else ctx.moveTo(x, y); });
      ctx.stroke();
    }
  }
  ctx.globalCompositeOperation = 'source-over';
}

/** Undo and redo over a list of strokes. */
export class Strokes {
  done: Stroke[] = [];
  private undone: Stroke[] = [];
  add(s: Stroke) { this.done.push(s); this.undone = []; }
  undo() { const s = this.done.pop(); if (s) this.undone.push(s); }
  redo() { const s = this.undone.pop(); if (s) this.done.push(s); }
  get canUndo() { return this.done.length > 0; }
  get canRedo() { return this.undone.length > 0; }
}

export interface View { scale: number; x: number; y: number }
/** Zoom by `factor` about a point (px from the stage centre), keeping that point still; scale is clamped to [1, max]. */
export function zoomAbout(v: View, factor: number, cx: number, cy: number, max = 10): View {
  const scale = Math.min(max, Math.max(1, v.scale * factor));
  const f = scale / v.scale;
  return clampPan({ scale, x: cx - (cx - v.x) * f, y: cy - (cy - v.y) * f }, 0, 0);
}
export function clampPan(v: View, w: number, h: number): View {
  if (v.scale <= 1) return { scale: 1, x: 0, y: 0 };
  const mx = (w * (v.scale - 1)) / 2 + w * 0.25, my = (h * (v.scale - 1)) / 2 + h * 0.25;
  return { scale: v.scale, x: w ? Math.max(-mx, Math.min(mx, v.x)) : v.x, y: h ? Math.max(-my, Math.min(my, v.y)) : v.y };
}

/** What the repair editor hands back when saved. */
export interface RepairOut {
  strokes: Stroke[]; viewbox: ViewBox; png: string; note: string;
  pixels_added: string; pixels_erased: string;
  raw_png?: string; smooth_png?: string; smooth_svg?: string; grid?: number; smooth_strength?: number;
}

// ------------------------------------------------------------------ working frame

const PATH_ARGS: Record<string, number> = { M: 2, L: 2, T: 2, C: 6, S: 4, Q: 4, A: 7, H: 1, V: 1, Z: 0 };

/** Bounding box [x0, y0, x1, y1] of a path's points (control points included, so never smaller than the curve). */
export function pathBBox(d: string): [number, number, number, number] | null {
  const toks = d.match(/[A-Za-z]|-?\d*\.?\d+(?:e[-+]?\d+)?/gi) ?? [];
  let x = 0, y = 0, sx = 0, sy = 0, cmd = '', i = 0;
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  const add = (px: number, py: number) => { x0 = Math.min(x0, px); y0 = Math.min(y0, py); x1 = Math.max(x1, px); y1 = Math.max(y1, py); };
  while (i < toks.length) {
    if (/[A-Za-z]/.test(toks[i])) { cmd = toks[i++]; if (/z/i.test(cmd)) { x = sx; y = sy; } continue; }
    const up = cmd.toUpperCase(), rel = cmd !== up, n = PATH_ARGS[up];
    if (!n) { i++; continue; }
    const a = toks.slice(i, i + n).map(Number);
    if (a.length < n || a.some((v) => !Number.isFinite(v))) break;
    i += n;
    const ox = rel ? x : 0, oy = rel ? y : 0;
    if (up === 'H') x = a[0] + ox;
    else if (up === 'V') y = a[0] + oy;
    else if (up === 'A') { x = a[5] + ox; y = a[6] + oy; }
    else {
      for (let j = 0; j < n - 2; j += 2) add(a[j] + ox, a[j + 1] + oy);   // control points
      x = a[n - 2] + ox; y = a[n - 1] + oy;
    }
    add(x, y);
    if (up === 'M') { sx = x; sy = y; cmd = rel ? 'l' : 'L'; }
  }
  return x0 === Infinity ? null : [x0, y0, x1, y1];
}

/** The ink's bounding box in the SVG's own user units, from its paths, rects and circles; null when there is none. */
export function inkBBox(svg: string): [number, number, number, number] | null {
  let b: [number, number, number, number] | null = null;
  const take = (n: [number, number, number, number] | null) => { if (n) b = b ? [Math.min(b[0], n[0]), Math.min(b[1], n[1]), Math.max(b[2], n[2]), Math.max(b[3], n[3])] : n; };
  for (const m of svg.matchAll(/<path\b[^>]*?\sd\s*=\s*"([^"]*)"/g)) take(pathBBox(m[1]));
  const attr = (tag: string, name: string) => { const m = new RegExp(`\\s${name}\\s*=\\s*"(-?[\\d.]+)`).exec(tag); return m ? Number(m[1]) : 0; };
  for (const m of svg.matchAll(/<rect\b[^>]*>/g)) take([attr(m[0], 'x'), attr(m[0], 'y'), attr(m[0], 'x') + attr(m[0], 'width'), attr(m[0], 'y') + attr(m[0], 'height')]);
  for (const m of svg.matchAll(/<circle\b[^>]*>/g)) { const r = attr(m[0], 'r'); take([attr(m[0], 'cx') - r, attr(m[0], 'cy') - r, attr(m[0], 'cx') + r, attr(m[0], 'cy') + r]); }
  return b;
}

/**
 * The frame to work in: the ink's bounding box plus a margin on every side (25% of its size, and room for
 * any stroke width), keeping the ink's aspect ratio; the viewBox when the ink cannot be measured.
 * Ink may lie outside the viewBox (it does for glyphs drawn in a shared page frame), so the viewBox is not trusted.
 */
export function workFrame(svg: string, margin = 0.25): ViewBox {
  const b = inkBBox(svg);
  if (!b) return viewBoxOf(svg);
  const sw = Math.max(0, ...[...svg.matchAll(/stroke-width\s*=\s*"([\d.]+)"/g)].map((m) => Number(m[1])));
  const w = Math.max(b[2] - b[0], 1), h = Math.max(b[3] - b[1], 1);
  const mx = w * margin + sw, my = h * margin + sw;
  return [b[0] - mx, b[1] - my, w + 2 * mx, h + 2 * my];
}

/** The SVG with its viewBox replaced by `frame` and fixed width/height removed, so everything in the frame is drawn. */
export function retargetSvg(svg: string, frame: ViewBox): string {
  const vb = frame.map((v) => Math.round(v * 100) / 100).join(' ');
  return svg.replace(/<svg\b([^>]*)>/, (_, a: string) => {
    const attrs = a.replace(/\s(?:viewBox|width|height)\s*=\s*"[^"]*"/g, '');
    return `<svg${attrs} viewBox="${vb}">`;
  });
}

/** Largest size with the frame's aspect that fits a box. */
export function fitFrame(frame: ViewBox, boxW: number, boxH: number): { w: number; h: number } {
  if (!(boxW > 0 && boxH > 0)) return { w: 0, h: 0 };
  const s = Math.min(boxW / frame[2], boxH / frame[3]);
  return { w: frame[2] * s, h: frame[3] * s };
}

/**
 * Where a manuscript crop goes in the frame, as fractions of it: centred on the ink box. When the
 * source box size (pixels) is known the crop keeps that scale (crop pixels per source pixel); else it is fitted inside the ink box.
 */
export function cropPlacement(ink: [number, number, number, number], frame: ViewBox, natW: number, natH: number, srcW?: number, srcH?: number) {
  const iw = ink[2] - ink[0], ih = ink[3] - ink[1], cx = (ink[0] + ink[2]) / 2, cy = (ink[1] + ink[3]) / 2;
  let w: number, h: number;
  if (srcW && srcH && srcW > 1 && srcH > 1 && natW > 0 && natH > 0) { w = iw * (natW / srcW); h = ih * (natH / srcH); }
  else { const s = Math.min(iw / Math.max(natW, 1), ih / Math.max(natH, 1)); w = natW * s; h = natH * s; }
  return { left: (cx - w / 2 - frame[0]) / frame[2], top: (cy - h / 2 - frame[1]) / frame[3], width: w / frame[2], height: h / frame[3] };
}
