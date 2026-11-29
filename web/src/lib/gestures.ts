export interface PressPoint { x: number; y: number; t: number }
export type PressKind = 'tap' | 'longpress' | 'drag';

/** A press held at least this long, without moving, is a long-press. */
export const LONG_PRESS_MS = 500;
/** Movement beyond this many pixels makes a press a drag. */
export const DRIFT_PX = 8;

export function classifyPress(down: PressPoint, up: PressPoint): PressKind {
  if (Math.hypot(up.x - down.x, up.y - down.y) > DRIFT_PX) return 'drag';
  return up.t - down.t >= LONG_PRESS_MS ? 'longpress' : 'tap';
}

/** A square view onto the canvas: top-left corner and side, in canvas units. */
export interface View { x: number; y: number; w: number }
export interface Rect { left: number; top: number; width: number; height: number }

/** Where a square viewBox is drawn inside an element (preserveAspectRatio "xMidYMid meet"). */
function fitted(r: Rect) {
  const side = Math.max(1, Math.min(r.width, r.height));
  return { side, ox: r.left + (r.width - side) / 2, oy: r.top + (r.height - side) / 2 };
}

/** A screen point (client px) as canvas units under the view. */
export function toCanvasPt(v: View, r: Rect, cx: number, cy: number): { x: number; y: number } {
  const f = fitted(r);
  return { x: v.x + ((cx - f.ox) * v.w) / f.side, y: v.y + ((cy - f.oy) * v.w) / f.side };
}

/** Clamp a view's zoom to [minW, maxW] (side in canvas units) and keep part of the canvas on screen. */
export function clampView(v: View, canvas: number, minW = canvas / 10, maxW = canvas * 1.5): View {
  const w = Math.min(maxW, Math.max(minW, v.w));
  const slack = w * 0.75;   // up to three quarters of the view may be off the canvas
  const lo = (n: number) => Math.min(canvas - w + slack, Math.max(-slack, n));
  return { x: lo(v.x), y: lo(v.y), w };
}

/**
 * Pinch-and-pan: the view after two fingers moved from (a0, b0) to (a1, b1) (client px), starting
 * from `start`. The canvas point under the fingers' midpoint stays under it; the spread sets zoom.
 */
export function pinchView(start: View, r: Rect, a0: { x: number; y: number }, b0: { x: number; y: number },
  a1: { x: number; y: number }, b1: { x: number; y: number }, canvas: number): View {
  const d0 = Math.max(1, Math.hypot(b0.x - a0.x, b0.y - a0.y)), d1 = Math.max(1, Math.hypot(b1.x - a1.x, b1.y - a1.y));
  const m0 = toCanvasPt(start, r, (a0.x + b0.x) / 2, (a0.y + b0.y) / 2);
  const w = Math.min(canvas * 1.5, Math.max(canvas / 10, (start.w * d0) / d1));
  const f = fitted(r), mx = (a1.x + b1.x) / 2, my = (a1.y + b1.y) / 2;
  return clampView({ x: m0.x - ((mx - f.ox) * w) / f.side, y: m0.y - ((my - f.oy) * w) / f.side, w }, canvas);
}

/** One-finger pan: the view after a finger moved from p0 to p1 (client px). */
export function panView(start: View, r: Rect, p0: { x: number; y: number }, p1: { x: number; y: number }, canvas: number): View {
  const k = start.w / fitted(r).side;
  return clampView({ x: start.x - (p1.x - p0.x) * k, y: start.y - (p1.y - p0.y) * k, w: start.w }, canvas);
}

/** Zoom by factor `k` (>1 zooms in) about a client point. */
export function zoomAt(v: View, r: Rect, cx: number, cy: number, k: number, canvas: number): View {
  const p = toCanvasPt(v, r, cx, cy), f = fitted(r);
  const w = Math.min(canvas * 1.5, Math.max(canvas / 10, v.w / k));
  return clampView({ x: p.x - ((cx - f.ox) * w) / f.side, y: p.y - ((cy - f.oy) * w) / f.side, w }, canvas);
}

/** Two taps this close in time (ms) and space (px) are a double-tap. */
export const DOUBLE_TAP_MS = 320;
export const DOUBLE_TAP_PX = 24;
export function isDoubleTap(prev: PressPoint | null, now: PressPoint): boolean {
  return !!prev && now.t - prev.t <= DOUBLE_TAP_MS && now.t >= prev.t && Math.hypot(now.x - prev.x, now.y - prev.y) <= DOUBLE_TAP_PX;
}

/**
 * The rotate-and-scale handle: a finger dragged from p0 to p1 around a centre (all client px).
 * Returns the scale factor (distance ratio) and the turn in degrees (clockwise on screen).
 */
export function handleDelta(c: { x: number; y: number }, p0: { x: number; y: number }, p1: { x: number; y: number }): { k: number; deg: number } {
  const d0 = Math.max(1, Math.hypot(p0.x - c.x, p0.y - c.y)), d1 = Math.max(1, Math.hypot(p1.x - c.x, p1.y - c.y));
  let deg = (Math.atan2(p1.y - c.y, p1.x - c.x) - Math.atan2(p0.y - c.y, p0.x - c.x)) * 180 / Math.PI;
  if (deg > 180) deg -= 360;
  if (deg < -180) deg += 360;
  return { k: d1 / d0, deg };
}
