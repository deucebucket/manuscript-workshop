// Where a dropdown menu goes: inside the viewport, flipped above its button when there is no room
// below, and as wide as its labels need (up to the viewport) so labels are not cut when there is room.
export interface Box { left: number; right: number; top: number; bottom: number }
export interface MenuSpot { top: number; left: number; maxH: number }

export const MENU_MARGIN = 8;
export const MENU_MIN_W = 220;

/** The menu's width: its content width, at least the minimum, at most the room the viewport leaves. */
export function menuWidth(contentW: number, vpW: number): number {
  return Math.max(Math.min(MENU_MIN_W, vpW - 2 * MENU_MARGIN), Math.min(contentW, vpW - 2 * MENU_MARGIN));
}

/** Left edge: aligned to the button's start or end, then shifted so the whole menu stays on screen. */
export function menuLeft(anchor: Box, w: number, vpW: number, align: 'start' | 'end'): number {
  const want = align === 'end' ? anchor.right - w : anchor.left;
  return Math.max(MENU_MARGIN, Math.min(vpW - w - MENU_MARGIN, want));
}

/** Top and height: below the button when it has room (or more than above), else above it; scrolls past the cap. */
export function placeMenu(anchor: Box, vp: { w: number; h: number }, w: number, align: 'start' | 'end', contentH = 420): MenuSpot {
  const left = menuLeft(anchor, w, vp.w, align);
  const below = vp.h - anchor.bottom - 12;
  const above = anchor.top - 16;
  if (below > 220 || below >= Math.min(above, contentH)) return { top: anchor.bottom + 4, left, maxH: Math.max(80, below) };
  const h = Math.max(80, Math.min(contentH, above));
  return { top: Math.max(MENU_MARGIN, anchor.top - h - 4), left, maxH: h };
}
