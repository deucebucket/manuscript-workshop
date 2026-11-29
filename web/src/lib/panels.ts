// Sizes of the resizable panels (library, side panel, chat, text beside the page), kept per device.

export interface PanelSpec { min: number; max: number; def: number; step: number }

/** Widths in px; `text` is the share of the stage the text takes beside the page (0..1). */
export const PANELS = {
  nav: { min: 200, max: 480, def: 272, step: 16 },
  sheet: { min: 280, max: 640, def: 360, step: 16 },
  chat: { min: 300, max: 720, def: 400, step: 16 },
  text: { min: 0.2, max: 0.8, def: 0.5, step: 0.05 },
} satisfies Record<string, PanelSpec>;
export type PanelId = keyof typeof PANELS;
export type Sizes = Record<PanelId, number>;

export const defaults = (): Sizes => ({ nav: PANELS.nav.def, sheet: PANELS.sheet.def, chat: PANELS.chat.def, text: PANELS.text.def });

export const clamp = (spec: PanelSpec, v: number): number => (Number.isFinite(v) ? Math.min(spec.max, Math.max(spec.min, v)) : spec.def);

/** A drag of `delta` px from `start`. `dir` is +1 when dragging right grows the panel (a panel on
 *  the left), -1 for panels on the right. */
export const dragTo = (spec: PanelSpec, start: number, delta: number, dir: 1 | -1): number => clamp(spec, start + dir * delta);

/** Keyboard resizing on a separator: arrows step (Shift: four steps), Home/End jump to the limits. */
export function keyResize(spec: PanelSpec, cur: number, key: string, shift: boolean, dir: 1 | -1): number | null {
  const step = spec.step * (shift ? 4 : 1);
  switch (key) {
    case 'ArrowLeft': return clamp(spec, cur - dir * step);
    case 'ArrowRight': return clamp(spec, cur + dir * step);
    case 'Home': return spec.min;
    case 'End': return spec.max;
    case 'Enter': return spec.def;
    default: return null;
  }
}

const KEY = 'ws-panels-v1';
type Store = Pick<Storage, 'getItem' | 'setItem'>;
export type DeviceStore = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

/** Saved sizes, each clamped; anything missing or unreadable is the default. */
export function loadSizes(store: Store | null): Sizes {
  const out = defaults();
  try {
    const raw = store?.getItem(KEY);
    const v = raw ? JSON.parse(raw) : null;
    if (v && typeof v === 'object') for (const k of Object.keys(PANELS) as PanelId[]) if (typeof v[k] === 'number') out[k] = clamp(PANELS[k], v[k]);
  } catch { /* blocked storage or bad JSON: defaults */ }
  return out;
}

export function saveSizes(store: Store | null, s: Sizes): void {
  try { store?.setItem(KEY, JSON.stringify(s)); } catch { /* private mode, quota */ }
}

/** Side panels shrink (never below their minimum) so the page keeps at least `viewerMin` px. */
export function fit(s: Sizes, width: number, open: { nav: boolean; sheet: boolean; chat: boolean }, viewerMin = 360): Sizes {
  const out = { ...s };
  const order: ('chat' | 'sheet' | 'nav')[] = ['chat', 'sheet', 'nav'];
  const used = () => order.reduce((a, k) => a + (open[k] ? out[k] : 0), 0);
  for (const k of order) {
    const over = used() + viewerMin - width;
    if (over <= 0) break;
    if (open[k]) out[k] = Math.max(PANELS[k].min, out[k] - over);
  }
  return out;
}

export function deviceStore(): DeviceStore | null {
  try { return typeof localStorage === 'undefined' ? null : localStorage; } catch { return null; }
}
