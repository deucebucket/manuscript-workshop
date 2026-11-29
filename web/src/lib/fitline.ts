// Text over the image: how a line fits its box. The same rule as the native app
// (`textpane::fit_line`): the size follows the box's height; "line" stretches or narrows the line to
// the box's width within FIT_SCALE (beyond it the size shrinks, or the line stays shorter), "natural"
// keeps the font's proportions and only shrinks a line that is too wide.
export type TextFit = 'line' | 'natural';
export const FIT_SCALE: [number, number] = [0.5, 2.5];

/** Font size (px) and horizontal scale for a line `widthPerPx` px wide per px of font size, in a `boxW` x `boxH` box. */
export function fitLine(widthPerPx: number, boxW: number, boxH: number, fit: TextFit): { size: number; scaleX: number } {
  const size = Math.min(160, Math.max(5, boxH * 0.78));
  const w = widthPerPx * size;
  if (!(w > 0) || !(boxW > 0)) return { size, scaleX: 1 };
  const s = boxW / w;
  if (fit === 'natural') return s < 1 ? { size: Math.max(3, size * s), scaleX: 1 } : { size, scaleX: 1 };
  if (s < FIT_SCALE[0]) return { size: Math.max(3, (size * s) / FIT_SCALE[0]), scaleX: FIT_SCALE[0] };
  return { size, scaleX: Math.min(s, FIT_SCALE[1]) };
}
