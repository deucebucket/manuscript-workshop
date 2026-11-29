/** "Trace it": the pure parts (geometry, strokes, payload) of the finger-tracing task. */

export type XY = [number, number];
/** One pen stroke, points in page pixels. `sure` = the drawn order is the pen direction. */
export interface Stroke { pts: XY[]; sure: boolean }
/** A crop to trace: page pixel box `[x0, y0, x1, y1]`. */
export type Box = [number, number, number, number];

export interface TraceMeta { set: string; id: string; page: string; box: Box; hint?: string | null }

/** What the server stores of one submission (strokes only when asked for). */
export interface TraceSubmission {
  key: string; user: string; ts_ms: number;
  data: { task: string; task_id: string; set: string; page: string; box: Box; note: string; skipped: boolean; stroke_count?: number; strokes?: { pts: XY[]; direction_sure: boolean }[] };
}

/** Round to two decimals (0.01 page pixel is far below any finger). */
export const r2 = (n: number) => Math.round(n * 100) / 100;

/** Map a point given in the svg's own client space (via its inverse CTM) into the stroke; clamps to the box. */
export function clampToBox(p: XY, box: Box): XY {
  return [Math.min(box[2], Math.max(box[0], p[0])), Math.min(box[3], Math.max(box[1], p[1]))];
}

/** Whether a new point is far enough (in screen pixels) from the last one to be worth keeping. */
export function farEnough(last: XY | undefined, p: XY, pagePxPerScreenPx: number, minScreenPx = 1.5): boolean {
  if (!last) return true;
  return Math.hypot(p[0] - last[0], p[1] - last[1]) >= minScreenPx * pagePxPerScreenPx;
}

/** SVG path data of a stroke; a single point becomes a tiny dot-sized segment so it still draws. */
export function strokePath(pts: XY[]): string {
  if (!pts.length) return '';
  if (pts.length === 1) return `M${r2(pts[0][0])} ${r2(pts[0][1])}l0.01 0`;
  return pts.map((p, i) => `${i ? 'L' : 'M'}${r2(p[0])} ${r2(p[1])}`).join('');
}

/** What to POST for a finished tracing. */
export function submissionBody(task: string, strokes: Stroke[], opts: { note: string; skipped: boolean; viewport: { w: number; h: number } }) {
  return {
    task,
    skipped: opts.skipped,
    strokes: opts.skipped ? [] : strokes.filter((s) => s.pts.length).map((s) => ({ pts: s.pts.map(([x, y]) => [r2(x), r2(y)]), direction_sure: s.sure })),
    note: opts.note.trim(),
    viewport: { w: Math.round(opts.viewport.w), h: Math.round(opts.viewport.h) },
  };
}

/** Keys of the trace tasks this user has a submission for. */
export function tracedTasks(subs: Pick<TraceSubmission, 'user' | 'data'>[], me: string): Set<string> {
  return new Set(subs.filter((s) => s.user === me).map((s) => s.data.task));
}

/** Keep a view (scale and offset of the layer holding the crop) inside the stage so the crop always covers it. */
export function clampView(v: { s: number; x: number; y: number }, stageW: number, stageH: number, minS = 1, maxS = 12) {
  const s = Math.min(maxS, Math.max(minS, v.s));
  return { s, x: Math.min(0, Math.max(stageW - stageW * s, v.x)), y: Math.min(0, Math.max(stageH - stageH * s, v.y)) };
}

/** Zoom by `k` about the stage point (cx, cy), keeping that point fixed. */
export function zoomAbout(v: { s: number; x: number; y: number }, k: number, cx: number, cy: number, stageW: number, stageH: number) {
  const s = Math.min(12, Math.max(1, v.s * k));
  const f = s / v.s;
  return clampView({ s, x: cx - (cx - v.x) * f, y: cy - (cy - v.y) * f }, stageW, stageH);
}

/** The ink a task's line owns: polylines of `x, y, w` triples in page pixels. */
export interface Owned { line: string; strokes: number[][] }

/**
 * Mask paths for the dimming veil: the owned strokes at width w + `pad`, grouped into runs of equal rounded
 * width so a long stroke is a few paths, not one per segment. Page pixels.
 */
export function maskPaths(strokes: number[][], pad = 6): { d: string; w: number }[] {
  const out: { d: string; w: number }[] = [];
  for (const s of strokes) {
    let cur: { d: string; w: number } | null = null;
    for (let i = 0; i + 5 < s.length; i += 3) {
      const w = Math.max(1, Math.round((s[i + 2] + s[i + 5]) / 2 + pad));
      const seg = `${r2(s[i])} ${r2(s[i + 1])}L${r2(s[i + 3])} ${r2(s[i + 4])}`;
      if (cur && cur.w === w) cur.d += `L${r2(s[i + 3])} ${r2(s[i + 4])}`;
      else { cur = { d: `M${seg}`, w }; out.push(cur); }
    }
    if (s.length === 3) out.push({ d: `M${r2(s[0])} ${r2(s[1])}l0.01 0`, w: Math.max(1, Math.round(s[2] + pad)) });
  }
  return out;
}

/** Size to show a crop of `bw` x `bh` page pixels: fit the width, unless that is taller than `frac` of the viewport, then fit the height. */
export function fitSize(wrapW: number, viewportH: number, bw: number, bh: number, frac = 0.7): { w: number; h: number } {
  const maxH = Math.max(120, viewportH * frac);
  let w = Math.max(1, wrapW);
  if (w * (bh / bw) > maxH) w = maxH * (bw / bh);
  return { w, h: w * (bh / bw) };
}
