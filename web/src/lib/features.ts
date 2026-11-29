// What this server has turned on (`GET /api/features`). Views and tools that are not enabled are
// hidden and their data is never requested, so an install without them shows no dead buttons and
// logs no 404s.
import { extraView } from './extras';
import type { View } from './route';

/** The switches every server reports. A server with extras reports more (read as they come). */
export const VIEW_KEYS = ['lab', 'findings', 'chat', 'filters', 'counts', 'import', 'addons'] as const;
export type FeatureKey = (typeof VIEW_KEYS)[number];

export interface Features {
  /** The generic switches, and any others the server reports (`f.views.<name>`, undefined when absent). */
  views: Record<FeatureKey, boolean> & Partial<Record<string, boolean>>;
  /** Name of the assistant shown on the chat button; null means a generic name. */
  chat_label: string | null;
  /** Filter layer ids the server renders; empty means "whatever the page's layer list says". */
  filters: string[];
  mode: 'local' | 'proxy';
  /** The year symbol records may be dated against ("Before <year>"), from the config; null when unset. */
  date_cutoff: number | null;
  /** `fallback` when the server is too old to answer (no /api/features). */
  source: 'server' | 'fallback' | 'cache';
}

const all = (on: boolean) => Object.fromEntries(VIEW_KEYS.map((k) => [k, on])) as Record<FeatureKey, boolean>;

/** Without /api/features only the generic reading tools are shown; specialised views stay hidden. */
export const FALLBACK: Features = {
  views: { ...all(false), findings: true, counts: true, import: true, filters: true },
  chat_label: null, filters: [], mode: 'proxy', date_cutoff: null, source: 'fallback',
};

/** Read a features answer leniently: unknown keys are ignored, missing ones are off. */
export function parseFeatures(raw: unknown): Features {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const v = (r.views && typeof r.views === 'object' ? r.views : {}) as Record<string, unknown>;
  const views: Features['views'] = all(false);
  for (const [k, on] of Object.entries(v)) if (/^[a-z][a-z0-9-]{0,39}$/.test(k)) views[k] = on === true;
  const label = typeof r.chat_label === 'string' && r.chat_label.trim() ? r.chat_label.trim() : null;
  const filters = Array.isArray(r.filters) ? r.filters.filter((x): x is string => typeof x === 'string') : [];
  const cutoff = typeof r.date_cutoff === 'number' && Number.isInteger(r.date_cutoff) ? r.date_cutoff : null;
  return { views, chat_label: label, filters, mode: r.mode === 'local' ? 'local' : 'proxy', date_cutoff: cutoff, source: 'server' };
}

/** Views the generic app has its own screen for. Any other view needs the extra that adds it (see extras.ts). */
export const CORE_VIEWS: readonly View[] = ['page', 'compare', 'findings', 'filters', 'chat'];

/** The view a route shows, and whether it is on. The page and side-by-side views are always on. */
export function viewEnabled(f: Features, view: View, has: (v: View) => boolean = (v) => !!extraView(v)): boolean {
  if (view === 'page' || view === 'compare') return true;
  if (!CORE_VIEWS.includes(view) && !has(view)) return false;
  return f.views[view] ?? false;
}

export const chatLabel = (f: Features): string => f.chat_label ?? 'Assistant';

/** The server filter layers to offer: all the page has, narrowed to the configured ids when given. */
export function allowedLayers<T extends { id: string }>(f: Features, layers: T[]): T[] {
  if (!f.views.filters) return [];
  return f.filters.length ? layers.filter((l) => f.filters.includes(l.id)) : layers;
}

const KEY = 'ws-features';
type Fetcher = (url: string) => Promise<{ ok: boolean; status: number; json(): Promise<unknown> }>;

/** Ask the server. A 404 means an older server: the fallback. A network failure (offline) uses the
 *  answer remembered last time, else the fallback. */
export async function loadFeatures(fetcher: Fetcher = fetch, store: Pick<Storage, 'getItem' | 'setItem'> | null = safeStorage()): Promise<Features> {
  try {
    const res = await fetcher('/api/features');
    if (res.status === 404) return FALLBACK;
    if (!res.ok) return remembered(store) ?? FALLBACK;
    const f = parseFeatures(await res.json());
    try { store?.setItem(KEY, JSON.stringify(f)); } catch { /* storage full or blocked */ }
    return f;
  } catch {
    return remembered(store) ?? FALLBACK;
  }
}

function remembered(store: Pick<Storage, 'getItem'> | null): Features | null {
  try {
    const raw = store?.getItem(KEY);
    return raw ? { ...parseFeatures(JSON.parse(raw)), source: 'cache' } : null;
  } catch { return null; }
}

function safeStorage(): Storage | null {
  try { return typeof localStorage === 'undefined' ? null : localStorage; } catch { return null; }
}
