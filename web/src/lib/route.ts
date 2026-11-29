import { isValidId } from './layers';

export type View = 'page' | 'research' | 'tests' | 'chat' | 'lab' | 'fonts' | 'explore' | 'groups' | 'filters' | 'atlas' | 'compare' | 'label';
/** `l` and `c` (filters view only): the shown layer and the layer compared against it.
 *  `a` and `b` (compare view only): left and right reading targets (`page:<id>` or `item:<key>`). */
export interface Route { m: string | null; p: string | null; view: View; t: string | null; l?: string | null; c?: string | null; a?: string | null; b?: string | null }

const empty = (view: View = 'page'): Route => ({ m: null, p: null, view, t: null });

/**
 * `#/m/<slug>/p/<page>` (page view; both parts optional), `#/m/<slug>/research`,
 * `#/m/<slug>/tests[/<key>]`, `#/m/<slug>/explore[/<section>[/<key>]]`, `#/chat` (the pop-out chat). `#/lab`, `#/research`,
 * `#/tests` and `#/explore` name a view without a manuscript (install shortcuts): the app fills in the first manuscript.
 * Anything else is the empty route.
 * `#/m/<slug>/p/<page>/filters[?l=<layer>&c=<layer>]` is the filters view of a page (ids that fail the id grammar are dropped).
 * `#/m/<slug>/atlas[/<type>[/<tab>]]` is the atlas view (`t` is `<type>` or `<type>/<tab>`).
 */
export function parseHash(hash: string): Route {
  const [path, query = ''] = hash.replace(/^#/, '').split('?', 2);
  const h = path;
  if (/^\/chat\/?$/.test(h)) return empty('chat');
  const bare = /^\/(lab|research|tests|fonts|explore|groups|atlas|compare)\/?$/.exec(h);
  if (bare) return empty(bare[1] as View);
  const d = decodeURIComponent;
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
  mt = /^\/m\/([^/]+)\/research\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'research', t: null };
  mt = /^\/m\/([^/]+)\/lab(?:\/([^/]+))?\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'lab', t: mt[2] ? d(mt[2]) : null };
  mt = /^\/m\/([^/]+)\/groups(?:\/([^/]+))?\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'groups', t: mt[2] ? d(mt[2]) : null };
  mt = /^\/m\/([^/]+)\/fonts(?:\/([^/]+))?\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'fonts', t: mt[2] ? d(mt[2]) : null };
  mt = /^\/m\/([^/]+)\/explore((?:\/[^/]+){0,2})\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'explore', t: mt[2] ? mt[2].slice(1).split('/').map(d).join('/') : null };
  mt = /^\/m\/([^/]+)\/atlas((?:\/[^/]+){0,2})\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'atlas', t: mt[2] ? mt[2].slice(1).split('/').map(d).join('/') : null };
  mt = /^\/m\/([^/]+)\/label\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'label', t: null };
  mt = /^\/m\/([^/]+)\/tests(?:\/([^/]+))?\/?$/.exec(h);
  if (mt) return { m: d(mt[1]), p: null, view: 'tests', t: mt[2] ? d(mt[2]) : null };
  mt = /^\/m\/([^/]+)(?:\/p\/([^/]+))?\/?$/.exec(h);
  if (!mt) return empty();
  return { m: d(mt[1]), p: mt[2] ? d(mt[2]) : null, view: 'page', t: null };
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
  if (view === 'research') return `${base}/research`;
  if (view === 'label') return `${base}/label`;
  if (view === 'tests') return r.t ? `${base}/tests/${encodeURIComponent(r.t)}` : `${base}/tests`;
  if (view === 'groups') return r.t ? `${base}/groups/${encodeURIComponent(r.t)}` : `${base}/groups`;
  if (view === 'fonts') return r.t ? `${base}/fonts/${encodeURIComponent(r.t)}` : `${base}/fonts`;
  if (view === 'explore') return r.t ? `${base}/explore/${r.t.split('/').map(encodeURIComponent).join('/')}` : `${base}/explore`;
  if (view === 'atlas') return r.t ? `${base}/atlas/${r.t.split('/').map(encodeURIComponent).join('/')}` : `${base}/atlas`;
  if (view === 'lab') return r.t ? `${base}/lab/${encodeURIComponent(r.t)}` : `${base}/lab`;
  return r.p ? `${base}/p/${encodeURIComponent(r.p)}` : base;
}

/** localStorage key of the manuscript last opened (install shortcuts like `#/lab` reopen it). */
export const LAST_MS_KEY = 'ws-last-manuscript';
/** The manuscript a bare route (`#/lab`, `#/research`, …) opens: the last one used, else the first. */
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
