// Everything a page turn needs in one request (`GET /api/manuscripts/{m}/pages/{p}/bundle`), with a
// fallback to the separate routes on a server that does not have it yet.
import { api, ApiError, type Annotation, type PageCounts, type PageDetail, type TextLayer } from './api';
import { groupParts, type OverlayMeta } from './overlay';

export interface PageData {
  detail: PageDetail;
  annotations: Annotation[];
  overlays: OverlayMeta[];
  text: TextLayer[];
  counts: PageCounts | null;
  /** The extra parts asked for (see `Want`), by id. */
  parts: Record<string, unknown[]>;
}

/** An extra part of the page: its bundle key and the route that answers it alone. */
export interface WantedPart { id: string; fetch: (m: string, p: string) => Promise<unknown[]> }
export interface Want { counts: boolean; parts: WantedPart[] }

const arr = <T>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);
const pick = (o: Record<string, unknown>, ...keys: string[]) => keys.map((k) => o[k]).find((v) => v !== undefined);

/** Read a bundle answer. The page detail may be nested (`page` or `detail`) or flat; list names
 *  vary a little between server versions, so the common spellings are accepted. */
export function parseBundle(raw: unknown, partIds: string[] = []): PageData | null {
  if (!raw || typeof raw !== 'object') return null;
  const o = raw as Record<string, unknown>;
  const nested = pick(o, 'detail', 'page');
  const detail = (nested && typeof nested === 'object' ? nested : o) as PageDetail;
  if (!detail?.image || typeof detail.tiles_url !== 'string') return null;
  const counts = pick(o, 'counts');
  return {
    detail,
    annotations: arr<Annotation>(pick(o, 'annotations', 'notes')),
    overlays: groupParts(arr<OverlayMeta>(pick(o, 'overlays', 'overlay_layers'))),
    text: arr<TextLayer>(pick(o, 'text', 'text_layers', 'texts')),
    counts: counts && typeof counts === 'object' ? (counts as PageCounts) : null,
    parts: Object.fromEntries(partIds.filter((id) => o[id] !== undefined).map((id) => [id, arr(o[id])])),
  };
}

export interface Loaders {
  bundle: (m: string, p: string) => Promise<unknown>;
  separate: (m: string, p: string, want: Want) => Promise<PageData>;
}

/** Remembers that the server has no bundle route, so a 404 is asked for once per session. */
export class PageLoader {
  supported: boolean | null = null;
  constructor(private l: Loaders) {}

  async load(m: string, p: string, want: Want): Promise<PageData> {
    if (this.supported !== false) {
      try {
        const d = parseBundle(await this.l.bundle(m, p), want.parts.map((x) => x.id));
        if (d) {
          this.supported = true;
          // A part the bundle of this server does not carry comes from its own route.
          const missing = want.parts.filter((x) => !(x.id in d.parts));
          const got = await Promise.all(missing.map((x) => x.fetch(m, p).catch(() => [] as unknown[])));
          missing.forEach((x, i) => (d.parts[x.id] = got[i]));
          return d;
        }
        this.supported = false;
      } catch (e) {
        if (routeMissing(e)) this.supported = false;
        else throw e;
      }
    }
    return this.l.separate(m, p, want);
  }
}

/** A 404 for the route itself (an older server), not for a missing page: the server's fallback
 *  answers "no such route", a proxy or static server answers without a JSON body. */
export const routeMissing = (e: unknown): boolean =>
  e instanceof ApiError && (e.status === 404 || e.status === 405) && (e.code === 'error' || /no such route/i.test(`${e.code} ${e.message}`));

const enc = encodeURIComponent;

export const pageLoader = new PageLoader({
  bundle: async (m, p) => {
    const res = await fetch(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/bundle`);
    if (!res.ok) {
      let code = 'error', msg = `${res.status} ${res.statusText}`;
      try { const j = await res.json(); code = j.error ?? j.code ?? code; msg = j.message ?? j.error ?? msg; } catch { /* not JSON */ }
      throw new ApiError(res.status, code, msg);
    }
    return res.json();
  },
  separate: async (m, p, want) => {
    const [detail, annotations, overlays, text, counts, extra] = await Promise.all([
      api.page(m, p),
      api.annotations(m, p),
      api.pageOverlays(m, p).catch(() => [] as OverlayMeta[]),
      api.pageText(m, p).catch(() => [] as TextLayer[]),
      want.counts ? api.counts(m, p).catch(() => null) : Promise.resolve(null),
      Promise.all(want.parts.map((x) => x.fetch(m, p).catch(() => [] as unknown[]))),
    ]);
    return { detail, annotations, overlays, text, counts, parts: Object.fromEntries(want.parts.map((x, i) => [x.id, extra[i]])) };
  },
});
