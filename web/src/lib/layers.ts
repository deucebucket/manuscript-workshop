/** Image filter layers of a page: the list the server sends, the checks on it, and the viewer's geometry. */

export const ID_RE = /^[A-Za-z0-9_.-]{1,80}$/;
export const isValidId = (s: unknown): s is string => typeof s === 'string' && ID_RE.test(s) && s !== '.' && s !== '..';

export type LayersStatus = 'ready' | 'pending' | 'failed' | 'disabled';
export interface FilterLayer { id: string; label: string; group: string; info: string; base: string; original?: boolean }
/** `partial`: only the pre-rendered layers exist so far (the rest renders on request); `running`: that render is on. */
export interface LayersState { status: LayersStatus; version: string; layers: FilterLayer[]; error: string | null; partial?: boolean; running?: boolean }

/** Groups in display order, most useful first; anything the server adds that is not listed goes last. */
export const GROUPS: { id: string; label: string }[] = [
  { id: 'original', label: 'Original' }, { id: 'erasure', label: 'Erasure' }, { id: 'gamma', label: 'Gamma' },
  { id: 'contrast', label: 'Contrast' }, { id: 'ink', label: 'Ink' }, { id: 'colour', label: 'Colour' }, { id: 'channels', label: 'Channels' },
  { id: 'decorrelation', label: 'Decorrelation' }, { id: 'multispectral', label: 'Multispectral' }, { id: 'binarised', label: 'Binarised' },
];
export const groupLabel = (g: string) => GROUPS.find((x) => x.id === g)?.label ?? (isValidId(g) ? g : 'Other');
const groupRank = (g: string) => { const i = GROUPS.findIndex((x) => x.id === g); return i < 0 ? GROUPS.length : i; };

export const ORIGINAL_ID = 'original';
const MAX_LABEL = 80, MAX_INFO = 4000, MAX_LAYERS = 200;

/**
 * The tile base of a layer ("/iiif-layers/<m>/<p>/<key>/<layer>") from the server-given info.json path,
 * or null. Only that exact shape for this manuscript, page and layer is accepted.
 */
export function layerBase(iiif: unknown, m: string, p: string, layer: string): string | null {
  if (typeof iiif !== 'string' || !isValidId(m) || !isValidId(p) || !isValidId(layer)) return null;
  if (!iiif.startsWith('/iiif-layers/') || !iiif.endsWith('/info.json') || iiif.length > 300) return null;
  const parts = iiif.slice(1).split('/');   // iiif-layers, m, p, key, layer, info.json
  if (parts.length !== 6 || parts.slice(1).some((s) => !isValidId(s))) return null;
  if (parts[1] !== m || parts[2] !== p || parts[4] !== layer || parts[5] !== 'info.json') return null;
  return '/' + parts.slice(0, 5).join('/');
}

const cleanText = (v: unknown, max: number) => (typeof v === 'string' ? v.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, '').slice(0, max) : '');

/** Check the server's layer list. Bad entries are dropped (never repaired), order is by group then as sent. */
export function parseLayers(raw: unknown, m: string, p: string): LayersState {
  const o = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const status: LayersStatus = o.status === 'ready' || o.status === 'pending' || o.status === 'failed' || o.status === 'disabled' ? o.status : 'failed';
  const seen = new Set<string>(), layers: FilterLayer[] = [];
  const list = Array.isArray(o.layers) ? o.layers.slice(0, MAX_LAYERS) : [];
  for (const it of list) {
    const e = (it && typeof it === 'object' ? it : {}) as Record<string, unknown>;
    if (!isValidId(e.id) || e.id === ORIGINAL_ID || seen.has(e.id)) continue;
    const base = layerBase(e.iiif, m, p, e.id);
    if (!base) continue;
    seen.add(e.id);
    const group = isValidId(e.group) ? e.group : 'other';
    layers.push({ id: e.id, label: cleanText(e.label, MAX_LABEL) || e.id, group, info: cleanText(e.info, MAX_INFO), base });
  }
  const ranked = layers.map((l, i) => ({ l, i })).sort((a, b) => groupRank(a.l.group) - groupRank(b.l.group) || a.i - b.i).map((x) => x.l);
  const err = typeof o.error === 'string' ? cleanText(o.error, 300) : null;
  return { status, version: cleanText(o.version, 40), layers: ranked, error: err || null, partial: o.partial === true, running: o.running === true };
}

/** The page image itself as the first layer. `tilesUrl` is the page's own IIIF base from the page detail. */
export function originalLayer(tilesUrl: string, m: string, p: string): FilterLayer | null {
  if (tilesUrl !== `/iiif/${m}/${p}` || !isValidId(m) || !isValidId(p)) return null;
  return { id: ORIGINAL_ID, label: 'Original', group: 'original', info: 'The page image as imported, without any filter.', base: tilesUrl, original: true };
}

export interface GroupBlock { group: string; label: string; layers: FilterLayer[] }
export function groupLayers(layers: FilterLayer[]): GroupBlock[] {
  const out: GroupBlock[] = [];
  for (const l of layers) {
    const last = out[out.length - 1];
    if (last && last.group === l.group) last.layers.push(l); else out.push({ group: l.group, label: groupLabel(l.group), layers: [l] });
  }
  return out;
}

/** The layer `step` places after `id` (clamped at the ends); an unknown id counts as the first. */
export function stepLayer(layers: FilterLayer[], id: string | null, step: number): string | null {
  if (layers.length === 0) return null;
  const i = Math.max(0, layers.findIndex((l) => l.id === id));
  return layers[Math.min(layers.length - 1, Math.max(0, i + step))].id;
}

/** The id when it names a layer in the list, else the fallback. */
export function pickLayer(layers: FilterLayer[], id: string | null | undefined, fallback: string | null = null): string | null {
  return id && layers.some((l) => l.id === id) ? id : fallback;
}

// --- swipes ---------------------------------------------------------------------------------

export const SWIPE_MIN_PX = 48;
export const SWIPE_MAX_MS = 800;
/** A quick, mostly horizontal one-finger stroke. Leftward flips to the next layer. */
export function classifySwipe(dx: number, dy: number, ms: number): 'next' | 'prev' | null {
  if (ms > SWIPE_MAX_MS || Math.abs(dx) < SWIPE_MIN_PX || Math.abs(dx) < 1.6 * Math.abs(dy)) return null;
  return dx < 0 ? 'next' : 'prev';
}

/** Swipes flip layers only when the view is at (or just past) the fitted size, so they never fight a pan. */
export function atFitZoom(zoom: number, homeZoom: number): boolean {
  return zoom <= homeZoom * 1.06;
}

// --- compare ---------------------------------------------------------------------------------

export const DIVIDER_MIN = 0.03, DIVIDER_MAX = 0.97;
export const clampDivider = (f: number) => (Number.isFinite(f) ? Math.min(DIVIDER_MAX, Math.max(DIVIDER_MIN, f)) : 0.5);

export interface SpanVp { left: number; width: number }
export interface ClipRect { x: number; y: number; w: number; h: number }
/**
 * The part of layer B (the right-hand side) to draw, in image pixels, when the divider sits at the
 * fraction `f` of the screen width. `vp` is the visible span and `item` the image span, both in the
 * same viewport units. Null: the divider is right of the whole image, so B shows nothing.
 */
export function splitClip(f: number, vp: SpanVp, item: SpanVp, imgW: number, imgH: number): ClipRect | null {
  if (!(item.width > 0) || !(imgW > 0)) return null;
  const vx = vp.left + clampDivider(f) * vp.width;
  const ix = Math.min(imgW, Math.max(0, ((vx - item.left) / item.width) * imgW));
  const w = imgW - ix;
  return w < 0.5 ? null : { x: ix, y: 0, w, h: imgH };
}

/** A pointer x (client px) as a divider fraction inside a host that starts at `left` and is `width` wide. */
export const dividerFromPointer = (clientX: number, left: number, width: number) => clampDivider(width > 0 ? (clientX - left) / width : 0.5);

/** Layers to compare after the user picks `id` for side `side`; the two never name the same layer. */
export function pickCompare(a: string, b: string, side: 'a' | 'b', id: string): { a: string; b: string } {
  if (side === 'a') return id === b ? { a: id, b: a } : { a: id, b };
  return id === a ? { a: b, b: id } : { a, b: id };
}

// --- strokes preference ------------------------------------------------------------------------

export interface StrokePref { on: boolean; opacity: number }
const SKEY = 'ws-filters:strokes';
export function loadStrokePref(): StrokePref {
  try {
    const j = JSON.parse(localStorage.getItem(SKEY) ?? 'null');
    if (j && typeof j.on === 'boolean' && typeof j.opacity === 'number') return { on: j.on, opacity: Math.min(1, Math.max(0.05, j.opacity)) };
  } catch { /* no storage or bad value */ }
  return { on: false, opacity: 0.85 };
}
export function saveStrokePref(p: StrokePref): void {
  try { localStorage.setItem(SKEY, JSON.stringify(p)); } catch { /* private mode */ }
}

// --- quick filters ---------------------------------------------------------------------------

/** The filters people reach for first, in this order: the layer whose id or label matches. */
export const QUICK_FILTERS: RegExp[] = [/invert/i, /gamma[\s_-]*4|gamma4|\bg4\b/i, /erasure/i, /local[\s_-]*contrast/i];

/** The quick filters present in the list, in the order above (a layer is listed once). */
export function quickLayers(layers: FilterLayer[]): FilterLayer[] {
  const out: FilterLayer[] = [];
  for (const re of QUICK_FILTERS) {
    const hit = layers.find((l) => l.id !== ORIGINAL_ID && !out.includes(l) && (re.test(l.id) || re.test(l.label)));
    if (hit) out.push(hit);
  }
  return out;
}

/** The strip's blocks with a leading "Quick" block of those filters (the flip order of `layers` is unchanged). */
export function withQuick(blocks: GroupBlock[], layers: FilterLayer[]): GroupBlock[] {
  const q = quickLayers(layers);
  return q.length ? [{ group: 'quick', label: 'Quick', layers: q }, ...blocks] : blocks;
}

const LAST = (m: string) => `ws-filter-last:${m}`;
/** The last filter shown on a manuscript, remembered per viewer. */
export function loadLastFilter(m: string): string | null {
  try { const v = localStorage.getItem(LAST(m)); return v && isValidId(v) ? v : null; } catch { return null; }
}
export function saveLastFilter(m: string, id: string | null): void {
  try { if (id && id !== ORIGINAL_ID && isValidId(id)) localStorage.setItem(LAST(m), id); } catch { /* no storage */ }
}

const PINS = (m: string) => `ws-filter-pins:${m}`;
/** Filters pinned as favourites on a manuscript, kept per viewer (valid ids only, at most 24). */
export function loadPins(m: string): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(PINS(m)) ?? '[]');
    return Array.isArray(v) ? v.filter(isValidId).slice(0, 24) : [];
  } catch { return []; }
}
export function savePins(m: string, ids: string[]): void {
  try { localStorage.setItem(PINS(m), JSON.stringify(ids.filter(isValidId).slice(0, 24))); } catch { /* no storage */ }
}
export const togglePin = (pins: string[], id: string) => (pins.includes(id) ? pins.filter((x) => x !== id) : [...pins, id]);

/** A "Pinned" block of the pinned filters present on this page, in pin order, after the Quick block. */
export function withPins(blocks: GroupBlock[], layers: FilterLayer[], pins: string[]): GroupBlock[] {
  const got = pins.map((id) => layers.find((l) => l.id === id)).filter((l): l is FilterLayer => !!l && l.id !== ORIGINAL_ID);
  if (!got.length) return blocks;
  const at = blocks.length && blocks[0].group === 'quick' ? 1 : 0;
  return [...blocks.slice(0, at), { group: 'pinned', label: 'Pinned', layers: got }, ...blocks.slice(at)];
}

/** What a picker waits for after asking the server to render one layer. */
export type LayerWait = { s: 'found' } | { s: 'wait'; note: string } | { s: 'error'; note: string };
export function layerWait(st: LayersState, found: boolean): LayerWait {
  if (found) return { s: 'found' };
  if (st.status === 'disabled') return { s: 'error', note: 'Filter rendering is turned off on this server.' };
  if (st.status === 'failed') return { s: 'error', note: st.error ? `This filter could not be rendered: ${st.error}` : 'The server could not render this filter.' };
  if (st.status === 'pending' || st.running || st.partial) return { s: 'wait', note: 'Rendering this filter on the server...' };
  return { s: 'error', note: 'This filter is not available for this page.' };
}
