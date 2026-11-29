/** Normalized coordinates: [0,1] on each axis, relative to the image. */
export interface Pt { x: number; y: number }

const clamp01 = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);

/** Pixel position on an image of `w` x `h` to normalized, clamped to [0,1]. */
export function toNormalized(px: number, py: number, w: number, h: number): Pt {
  return { x: w > 0 ? clamp01(px / w) : 0, y: h > 0 ? clamp01(py / h) : 0 };
}

/** Normalized position (clamped to [0,1]) to pixels on an image of `w` x `h`. */
export function fromNormalized(nx: number, ny: number, w: number, h: number): Pt {
  return { x: clamp01(nx) * w, y: clamp01(ny) * h };
}
