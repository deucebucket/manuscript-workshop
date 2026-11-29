// The viewer toolbar: which items show, where the floating bar may sit, and what is remembered per
// device. The item list is the shared spec (design/viewer-toolbar.json), the same file the native
// app follows; this module is pure so tests can pin it.
import spec from '../../../design/viewer-toolbar.json';

export interface BarItem {
  id: string;
  kind?: 'filter';
  label: string;
  tooltip: string;
  lines?: boolean;
  assistant?: boolean;
}
export interface FilterPreset { id: string; label: string; recommended?: boolean }
export type BarPlace = 'float' | 'above' | 'below';

export const BAR_ITEMS = spec.items as BarItem[];
export const FILTER_PRESETS = spec.filter_presets as FilterPreset[];
export const DEFAULT_PLACE = spec.default_place as BarPlace;
export const AUTO_HIDE_MS = spec.auto_hide_ms as number;

/** The picker's presets: always all of them, first (docs/filters.md), each saying whether its layer is already rendered. */
export function presetEntries(layers: { id: string }[], presets: FilterPreset[] = FILTER_PRESETS): (FilterPreset & { rendered: boolean })[] {
  return presets.map((p) => ({ ...p, rendered: layers.some((l) => l.id === p.id) }));
}
/** Rendered layers that are not presets (listed after the live filters). */
export function otherLayers<T extends { id: string }>(layers: T[], presets: FilterPreset[] = FILTER_PRESETS): T[] {
  return layers.filter((l) => l.id !== 'original' && !presets.some((p) => p.id === l.id));
}

interface CtxLike { pageOpen: boolean; hasLines: boolean; features: { views: Record<string, boolean | undefined> } }
interface CmdLike<C> { when?: (c: C) => boolean }

/** The spec items to show for a context, in spec order. An item shows when its command's `when`
 *  holds; `lines` items also need positioned text lines and `assistant` items a configured assistant.
 *  The filter picker shows with a page open. */
export function barItems<C extends CtxLike>(ctx: C, get: (id: string) => CmdLike<C> | undefined, items: BarItem[] = BAR_ITEMS): BarItem[] {
  return items.filter((it) => {
    if (it.kind === 'filter') return ctx.pageOpen;
    const c = get(it.id);
    if (!c || !(c.when?.(ctx) ?? true)) return false;
    if (it.lines && !ctx.hasLines) return false;
    if (it.assistant && !ctx.features.views.chat) return false;
    return true;
  });
}

export interface Pt { x: number; y: number }
export interface Size { w: number; h: number }

/** Keep the bar inside the page area (margin px from every edge; a bar wider than the area sits at the margin). */
export function clampBar(pos: Pt, bar: Size, area: Size, margin = 8): Pt {
  const max = (a: number, b: number) => Math.max(margin, a - b - margin);
  return { x: Math.min(Math.max(margin, pos.x), max(area.w, bar.w)), y: Math.min(Math.max(margin, pos.y), max(area.h, bar.h)) };
}

/** Where the bar sits when the user never moved it: centred at the top. */
export const defaultBarPos = (bar: Size, area: Size, margin = 8): Pt => clampBar({ x: (area.w - bar.w) / 2, y: margin }, bar, area, margin);

export interface BarPrefs { place: BarPlace; pos: Pt | null; autoHide: boolean }
const K = { place: 'ws-vbar-place', pos: 'ws-vbar-pos', hide: 'ws-vbar-autohide' };

export function parsePrefs(get: (k: string) => string | null): BarPrefs {
  const p = get(K.place);
  const place: BarPlace = p === 'float' || p === 'above' || p === 'below' ? p : DEFAULT_PLACE;
  let pos: Pt | null = null;
  try {
    const o = JSON.parse(get(K.pos) ?? 'null');
    if (o && Number.isFinite(o.x) && Number.isFinite(o.y)) pos = { x: o.x, y: o.y };
  } catch { /* unreadable: use the default spot */ }
  return { place, pos, autoHide: get(K.hide) === '1' };
}

export function loadPrefs(): BarPrefs {
  try { return parsePrefs((k) => localStorage.getItem(k)); } catch { return parsePrefs(() => null); }
}
export function savePrefs(p: BarPrefs): void {
  try {
    localStorage.setItem(K.place, p.place);
    localStorage.setItem(K.pos, JSON.stringify(p.pos));
    localStorage.setItem(K.hide, p.autoHide ? '1' : '0');
  } catch { /* private mode */ }
}

export interface Measure { px: number; pctWidth: number; deg: number }
/** Length of a line between two image-pixel points (px, and as % of the image width) and its angle
 *  from horizontal: 0 = left to right, counter-clockwise positive as on a protractor (image y runs down). */
export function measure(a: Pt, b: Pt, imageW: number): Measure {
  const dx = b.x - a.x, dy = b.y - a.y;
  const px = Math.hypot(dx, dy);
  let deg = (Math.atan2(0 - dy, dx) * 180) / Math.PI;
  if (Object.is(deg, -0)) deg = 0;
  return { px, pctWidth: imageW > 0 ? (px / imageW) * 100 : 0, deg };
}
