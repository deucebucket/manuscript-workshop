import { isValidId } from './layers';

/** The views every build has. Other names are views an extra adds (see extras.ts). */
export type CoreView = 'page' | 'findings' | 'chat' | 'filters' | 'compare';
// eslint-disable-next-line @typescript-eslint/ban-types
export type View = CoreView | (string & {});
/** `l` and `c` (filters view only): the shown layer and the layer compared against it.
 *  `a` and `b` (compare view only): left and right reading targets (`page:<id>` or `item:<key>`). */
export interface Route { m: string | null; p: string | null; view: View; t: string | null; l?: string | null; c?: string | null; a?: string | null; b?: string | null }

const empty = (view: View = 'page'): Route => ({ m: null, p: null, view, t: null });

/** A view name in a route: lower case letters, digits and dashes. */
const NAME = /^[a-z][a-z0-9-]{0,39}$/;
/** Names that are parts of other routes, never views. */
const RESERVED = new Set(['m', 'p', 'page', 'chat', 'filters']);

/**
 * `#/m/<slug>/p/<page>` (page view; both parts optional), `#/m/<slug>/<view>[/<part>[/<part>]]` (any
 * other view; `t` is the parts joined with `/`), `#/chat` (the pop-out chat). `#/<view>` names a view
 * without a manuscript (install shortcuts): the app fills in the last or first manuscript.
 * `#/m/<slug>/p/<page>/filters[?l=<layer>&c=<layer>]` is the filters view of a page (ids that fail
 * the id grammar are dropped); `#/m/<slug>/compare[?a=…&b=…]` the side-by-side view.
 * `aliases` maps old view names to current ones. Anything else is the empty route.
 */
export function parseHash(hash: string, aliases: Record<string, View> = {}): Route {
  const [path, query = ''] = hash.replace(/^#/, '').split('?', 2);
  const h = path;
  const name = (s: string): View | null => {
    const v = aliases[s] ?? s;
    return NAME.test(v) && !RESERVED.has(v) ? v : null;
  };
  if (/^\/chat\/?$/.test(h)) return empty('chat');
  const d = decodeURIComponent;
  const bare = /^\/([^/]+)\/?$/.exec(h);
  if (bare) { const v = name(bare[1]); return v ? empty(v) : empty(); }
  let mt = /^\/m\/([^/]+)\/compare\/?$/.exec(h);
  if (mt) {
    const q = new URLSearchParams(query);
    return { m: d(mt[1]), p: null, view: 'compare', t: null, a: q.get('a') || null, b: q.get('b') || null };
  }
  mt = /^\/m\/([^/]+)\/p\/([^/]+)\/filters\/?$/.exec(h);
  if (mt) {
    const q = new URLSearchParams(query), id = (k: string) => { const v = q.get(k); return v && isValidId(v) ? v : null; };
    return { m: d(mt[1]), p: d(mt[2]), view: 'filters', t: null, l: id('l'), c: id('c') };
  }
  mt = /^\/m\/([^/]+)(?:\/p\/([^/]+))?\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: mt[2] ? d(mt[2]) : null, view: 'page', t: null };
  mt = /^\/m\/([^/]+)\/([^/]+)((?:\/[^/]+){0,2})\/?$/.exec(h);
  const v = mt ? name(mt[2]) : null;
  if (!mt || !v) return empty();
  return { m: d(mt[1]), p: null, view: v, t: mt[3] ? mt[3].slice(1).split('/').map(d).join('/') : null };
}

export function formatHash(r: Partial<Route> & { m: string | null }): string {
  const view = r.view ?? 'page';
  if (view === 'chat') return '#/chat';
  if (!r.m) return '#/';
  const base = `#/m/${encodeURIComponent(r.m)}`;
  if (view === 'filters' && r.p) {
    const q = new URLSearchParams();
    if (r.l) q.set('l', r.l);
    if (r.c) q.set('c', r.c);
    const qs = q.toString();
    return `${base}/p/${encodeURIComponent(r.p)}/filters${qs ? `?${qs}` : ''}`;
  }
  if (view === 'compare') {
    const q = new URLSearchParams();
    if (r.a) q.set('a', r.a);
    if (r.b) q.set('b', r.b);
    const qs = q.toString();
    return `${base}/compare${qs ? `?${qs}` : ''}`;
  }
  if (view === 'page' || view === 'filters') return r.p ? `${base}/p/${encodeURIComponent(r.p)}` : base;
  return r.t ? `${base}/${view}/${r.t.split('/').map(encodeURIComponent).join('/')}` : `${base}/${view}`;
}

/** localStorage key of the manuscript last opened (install shortcuts like `#/lab` reopen it). */
export const LAST_MS_KEY = 'ws-last-manuscript';
/** The manuscript a bare route (`#/lab`, `#/findings`, …) opens: the last one used, else the first. */
export function pickManuscript(slugs: string[], last: string | null): string | null {
  if (last && slugs.includes(last)) return last;
  return slugs[0] ?? null;
}

/** Storage access that never throws (private mode, blocked storage). */
export function readLastManuscript(storage: Pick<Storage, 'getItem'> | null = globalThis.localStorage ?? null): string | null {
  try { return storage?.getItem(LAST_MS_KEY) ?? null; } catch { return null; }
}
export function rememberManuscript(slug: string, storage: Pick<Storage, 'setItem'> | null = globalThis.localStorage ?? null): void {
  try { storage?.setItem(LAST_MS_KEY, slug); } catch { /* no storage */ }
}
