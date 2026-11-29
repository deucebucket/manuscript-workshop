import { groupParts, mergeParts, type OverlayMeta } from './overlay';
import type { JobStatusDto, PlanViewDto, RemovePreviewDto, TextPreviewDto } from './importer';

export type Shape =
  | { type: 'point'; x: number; y: number }
  | { type: 'rect'; x: number; y: number; w: number; h: number }
  | { type: 'polygon'; pts: [number, number][] };
export interface Region { image: string; shape: Shape }
export type Kind = 'note' | 'footnote' | 'tag' | 'question' | 'finding';
export const KINDS: Kind[] = ['note', 'question', 'finding', 'footnote', 'tag'];

export interface Manuscript { slug: string; title: string; license: string | null }
export interface ImageVersion { sha256: string; width: number; height: number }
export interface Page {
  manuscript: string; page: string; label: string; order: number; image: ImageVersion;
  /** Thumbnail at a versioned, immutable URL (newer servers); cached for good, works offline once seen. */
  thumb?: string | null;
}
export interface PageDetail extends Page {
  tiles_url: string;
  /** The same tiles at a content-addressed URL (cached for good); absent while the pyramid is being rebuilt. */
  tiles_versioned?: string;
}
/** Where the viewer reads a page's tiles: the versioned URL when the server has one. */
export const tilesBase = (d: Pick<PageDetail, 'tiles_url' | 'tiles_versioned'>): string => d.tiles_versioned ?? d.tiles_url;
export interface Annotation {
  id: number; author: string; created_ms: number; updated_ms: number; status: string | null;
  manuscript: string; page: string; region: Region | null; kind: Kind; body: string;
  tags: string[]; parent: number | null;
  /** Filled-in template fields. */
  fields?: Record<string, string | string[] | number | null> | null;
}
export interface WsEvent { seq: number; ts_ms: number; author: string; kind: string; payload: any }
export interface NewAnnotation { kind: Kind; body: string; tags?: string[]; region?: Region; parent?: number; fields?: NoteFields | null }
export type NoteFields = Record<string, string | string[] | number | null>;
export type FieldType = 'choice' | 'multi' | 'text' | 'number';
export interface TemplateField { key: string; label: string; type: FieldType; options: string[] }
export interface Template { name: string; tag: string; fields: TemplateField[] }
export interface PresetGroup { name: string; tags: string[] }
export interface Palette { groups: PresetGroup[]; templates: Template[]; version?: number; author?: string }
export type FieldKind = 'number' | 'list' | 'sequence';
export interface FieldInfo {
  name: string; group: string[]; kind: FieldKind; legend: Record<string, string>; order: number;
  merged_into: string | null; builtin: boolean;
}
export interface CountItem { label?: string | null; value: number }
export type CountDetail = { items: CountItem[] } | { sequence: string[] };
export interface CountEntry extends Partial<FieldInfo> {
  field: string; value: number | null; note: string | null; author: string | null; ts_ms: number | null;
  data?: CountDetail | null; from?: string;
}
export interface CountRow { field: string; value: number | null; note: string | null; author: string; ts_ms: number; data: CountDetail | null }
export interface PageCounts { manuscript: string; page: string; fields: CountEntry[] }
export type CountInput = number | null | { value?: number | null; note?: string; items?: CountItem[]; sequence?: string[] };
export interface CountsExport {
  manuscript: string; fields: string[]; pages_total: number; pages_counted: number;
  pages: { page: string; label: string; counts: Record<string, number | null>; missing: string[] }[];
}
export interface CatalogueRow {
  index: number; id: string | null; manifest_url: string | null; title: string | null; shelfmark: string | null;
  date: string | null; licence: string | null; institution: string | null;
}
export interface DiscoverHit {
  source: string; title: string; institution: string | null; shelfmark: string | null; date: string | null;
  licence: string | null; thumbnail: string | null; manifest_url: string; landing_url: string | null;
}
export interface DiscoverSource { source: string; name: string; hits: DiscoverHit[]; error: { kind: string; message: string } | null }
export interface DiscoverAnswer { sources: DiscoverSource[]; available: string[]; page: number }

/** A versioned research record as the API returns it. */
export interface RecordView<T> { key: string; page: string | null; version: number; author: string; ts_ms: number; data: T }
export type FindingStatus = 'supported' | 'not_supported' | 'open_lead' | 'mixed' | 'info';
export interface FindingData {
  title: string; body: string; source: string | null; tags: string[]; status: FindingStatus;
  round: string | null; region: Region | null;
}
export type Finding = RecordView<FindingData>;
export type Verdict = 'pass' | 'fail' | 'mixed' | 'inconclusive' | 'info';
export interface Chart { kind: 'bar'; title: string; labels: string[]; values: number[] }
export interface TestDefData {
  name: string; round: string | null; explanation: string; controls: string; rule: string;
  source: string | null; order: number; tags: string[];
}
export interface TestResultData {
  test: string; page: string | null; verdict: Verdict; summary: string;
  numbers: Record<string, number | string>; chart: Chart | null; source: string | null;
}
export interface TestSummary { key: string; test: RecordView<TestDefData>; result: RecordView<TestResultData> | null; pages_with_results: number }
export interface TestDetail {
  key: string; test: RecordView<TestDefData>; result: RecordView<TestResultData> | null;
  history: RecordView<TestResultData>[]; page_results: RecordView<TestResultData>[];
}
export interface PageTest { key: string; name: string; round: string | null; result: RecordView<TestResultData> }
export interface LineBox { x: number; y: number; w: number; h: number }
/** One reading unit with the reader's confidence (machine readings only). */
export interface Glyph { t: string; conf?: number; box?: LineBox; /** Per-unit flags, e.g. `missed`, `no-ink`, `disagrees-all`. */ f?: string[] }
export interface TextLine { n: string; text: string; box: LineBox | null; glyphs?: Glyph[]; conf?: number; flags?: string[] }
export interface TextLayer { layer: string; label: string; font: boolean; note?: string; lines: TextLine[]; version: number; author: string }

export interface ChatMessage {
  id: number; conversation: string; author: string; role: 'user' | 'assistant' | 'notice';
  content: string; meta: Record<string, any>; ts_ms: number;
}
export interface ChatConversation { id: string; title: string; messages: number; updated_ms: number }
export interface ChatJob { job: number; conversation: string }
export interface ChatSent { job: number; position: number; message: ChatMessage }

export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string) { super(message); }
}

export async function call<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  if (!res.ok) {
    let code = 'error', msg = `${res.status} ${res.statusText}`;
    try { const j = await res.json(); code = j.error ?? j.code ?? code; msg = j.message ?? j.error ?? msg; } catch { /* not JSON */ }
    throw new ApiError(res.status, code, msg);
  }
  return res.json() as Promise<T>;
}

export const enc = encodeURIComponent;

/** The shared symbol-set copy per manuscript (see `api.symbols`). */
const SYMBOLS_TTL_MS = 5 * 60_000;
const symbolsCache = new Map<string, { at: number; p: Promise<import('./lab').SymbolSet[]> }>();
export const json = (method: string, body: unknown): RequestInit => ({
  method, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
});

export const api = {
  manuscripts: () => call<Manuscript[]>('/api/manuscripts'),
  pages: (m: string) => call<Page[]>(`/api/manuscripts/${enc(m)}/pages`),
  page: (m: string, p: string) => call<PageDetail>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}`),
  annotations: (m: string, p: string) => call<Annotation[]>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/annotations`),
  create: (m: string, p: string, a: NewAnnotation) =>
    call<Annotation>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/annotations`, json('POST', a)),
  update: (id: number, patch: { body?: string; status?: string; tags?: string[]; fields?: NoteFields }) =>
    call<Annotation>(`/api/annotations/${id}`, json('PATCH', patch)),
  counts: (m: string, p: string) => call<PageCounts>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/counts`),
  setCounts: (m: string, p: string, body: Record<string, CountInput>) =>
    call<PageCounts>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/counts`, json('PUT', body)),
  countFields: (m: string) => call<(FieldInfo & { field: string })[]>(`/api/manuscripts/${enc(m)}/count-fields`),
  putCountField: (m: string, id: string, f: Partial<FieldInfo> & { name: string }) =>
    call<FieldInfo & { field: string; version: number }>(`/api/manuscripts/${enc(m)}/count-fields/${enc(id)}`, json('PUT', f)),
  countHistory: (m: string, p: string) => call<CountRow[]>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/counts/history`),
  me: () => call<{ author: string }>('/api/me'),
  countsExport: (m: string) => call<CountsExport>(`/api/manuscripts/${enc(m)}/counts/export`),
  eventsSince: (since: number) => call<WsEvent[]>(`/api/events?since=${since}&limit=500`),
  /** Files the assistant may cite (`{enabled: false}` without an assistant, read as none). */
  chatSources: () => call<string[] | { enabled: false }>('/api/chat/sources').then((s) => (Array.isArray(s) ? s : [])),
  info: (tilesUrl: string) => call<{ sizes?: { width: number; height: number }[] }>(`${tilesUrl}/info.json`),
  findings: (m: string, q: { page?: string; scope?: 'book' } = {}) => {
    const qs = new URLSearchParams(Object.entries(q).filter(([, v]) => v) as [string, string][]).toString();
    return call<Finding[]>(`/api/manuscripts/${enc(m)}/findings${qs ? `?${qs}` : ''}`);
  },
  findingHistory: (m: string, key: string) => call<Finding[]>(`/api/manuscripts/${enc(m)}/findings/${enc(key)}/history`),
  tests: (m: string) => call<TestSummary[]>(`/api/manuscripts/${enc(m)}/tests`),
  test: (m: string, key: string) => call<TestDetail>(`/api/manuscripts/${enc(m)}/tests/${enc(key)}`),
  pageTests: (m: string, p: string) => call<PageTest[]>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/tests`),
  presets: (m: string) => call<Palette>(`/api/manuscripts/${enc(m)}/presets`),
  putPresets: (m: string, p: Palette) => call<Palette>(`/api/manuscripts/${enc(m)}/presets`, json('PUT', { groups: p.groups, templates: p.templates })),
  notesExportUrl: (m: string, csv = false) => `/api/manuscripts/${enc(m)}/notes/export${csv ? '?format=csv' : ''}`,
  /** Every symbol set (about 30 MB). One copy is shared by every view for SYMBOLS_TTL_MS; writes through this
   *  api drop it. The server answers repeats with 304 (ETag), so a refresh is cheap on the wire. */
  symbols: (m: string, fresh = false) => {
    const hit = symbolsCache.get(m);
    if (!fresh && hit && Date.now() - hit.at < SYMBOLS_TTL_MS) return hit.p;
    const p = call<import('./lab').SymbolSet[]>(`/api/manuscripts/${enc(m)}/symbols`);
    symbolsCache.set(m, { at: Date.now(), p });
    p.catch(() => { if (symbolsCache.get(m)?.p === p) symbolsCache.delete(m); });
    return p;
  },
  putSymbolSet: (m: string, set: string, body: { name: string; description?: string; order?: number }) =>
    call<unknown>(`/api/manuscripts/${enc(m)}/symbols/${enc(set)}`, json('PUT', body)).finally(() => symbolsCache.delete(m)),
  putSymbol: (m: string, set: string, id: string, body: { name: string; svg: string; anchors?: unknown[]; tags?: string[]; source?: string | null }) =>
    call<unknown>(`/api/manuscripts/${enc(m)}/symbols/${enc(set)}/${enc(id)}`, json('PUT', body)).finally(() => symbolsCache.delete(m)),
  compositions: (m: string) => call<RecordView<import('./lab').Composition>[]>(`/api/manuscripts/${enc(m)}/compositions`),
  putComposition: (m: string, key: string, c: import('./lab').Composition) =>
    call<RecordView<import('./lab').Composition>>(`/api/manuscripts/${enc(m)}/compositions/${enc(key)}`, json('PUT', c)),
  items: (m: string, q: { page?: string; tag?: string } = {}) => {
    const qs = new URLSearchParams(Object.entries(q).filter(([, v]) => v) as [string, string][]).toString();
    return call<import('./items').SavedItemRec[]>(`/api/manuscripts/${enc(m)}/items${qs ? `?${qs}` : ''}`);
  },
  item: (m: string, key: string) => call<import('./items').SavedItemRec>(`/api/manuscripts/${enc(m)}/items/${enc(key)}`),
  putItem: (m: string, key: string, item: import('./items').SavedItem) =>
    call<import('./items').SavedItemRec>(`/api/manuscripts/${enc(m)}/items/${enc(key)}`, json('PUT', item)),
  deleteItem: async (m: string, key: string) => {
    const res = await fetch(`/api/manuscripts/${enc(m)}/items/${enc(key)}`, { method: 'DELETE' });
    if (!res.ok) throw new ApiError(res.status, 'error', `${res.status} ${res.statusText}`);
  },
  links: (m: string, q: { item?: string; page?: string } = {}) => {
    const qs = new URLSearchParams(Object.entries(q).filter(([, v]) => v) as [string, string][]).toString();
    return call<import('./items').ItemLinkRec[]>(`/api/manuscripts/${enc(m)}/links${qs ? `?${qs}` : ''}`);
  },
  putLink: (m: string, key: string, link: import('./items').ItemLink) =>
    call<import('./items').ItemLinkRec>(`/api/manuscripts/${enc(m)}/links/${enc(key)}`, json('PUT', link)),
  deleteLink: async (m: string, key: string) => {
    const res = await fetch(`/api/manuscripts/${enc(m)}/links/${enc(key)}`, { method: 'DELETE' });
    if (!res.ok) throw new ApiError(res.status, 'error', `${res.status} ${res.statusText}`);
  },
  focus: (body: { manuscript: string; page: string; region?: Region | null }) => call<unknown>('/api/focus', json('POST', body)),
  equations: (m: string) => call<RecordView<import('./lab').Equation>[]>(`/api/manuscripts/${enc(m)}/equations`),
  putEquation: (m: string, key: string, e: import('./lab').Equation) =>
    call<RecordView<import('./lab').Equation>>(`/api/manuscripts/${enc(m)}/equations/${enc(key)}`, json('PUT', e)),
  textSummary: (m: string) => call<{ page: string; layer: string; label: string; lines: number; boxed: number }[]>(`/api/manuscripts/${enc(m)}/text/summary`),
  pageText: (m: string, p: string) => call<TextLayer[]>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/text`),
  /** Filter layers of a page. The first call starts the render; `render: false` only asks; `full` renders
   *  the rest when only the pre-rendered layers exist. */
  pageLayers: (m: string, p: string, render = true, full = false) =>
    call<unknown>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/layers${full ? '?full=1' : render ? '' : '?render=0'}`),
  /** The page's overlay layers, a split layer's parts joined into one entry (see `groupParts`). */
  pageOverlays: (m: string, p: string) => call<OverlayMeta[]>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/overlays`).then(groupParts),
  pageOverlay: (m: string, p: string, layer: string) => call<import('./overlay').OverlayData>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/overlays/${enc(layer)}`),
  /** A layer and all its parts (`<layer>.partN`), fetched together and drawn as one. */
  overlayLayer: async (m: string, p: string, meta: OverlayMeta) => {
    const names = meta.parts?.length ? meta.parts : [meta.layer];
    const parts = await Promise.all(names.map((n) => call<import('./overlay').OverlayData>(`/api/manuscripts/${enc(m)}/pages/${enc(p)}/overlays/${enc(n)}`)));
    return names.length === 1 ? parts[0] : mergeParts(parts, meta.version);
  },
  fontInfo: (m: string) => call<RecordView<{ media_type: string; sha256: string }>>(`/api/manuscripts/${enc(m)}/font/info`),
  fontVariants: (m: string) => call<import('./fontchoice').FontVariant[]>(`/api/manuscripts/${enc(m)}/font/variants`),
  /** The font file's address: it names the variant and the hash, so a new font is a new URL and is never served from an old cache. */
  fontUrl: (m: string, variant = 'default', sha = '') => `/api/manuscripts/${enc(m)}/font?variant=${encodeURIComponent(variant)}${sha ? `&v=${sha.slice(0, 16)}` : ''}`,
  importPreview: (input: string) =>
    call<{ plan_id: string; plan: PlanViewDto; expires_in_s: number }>('/api/import/preview', json('POST', { input })),
  importStart: (plan_id: string, edits: Record<string, string | boolean>) =>
    call<{ job: JobStatusDto }>('/api/import', json('POST', { plan_id, edits })),
  importJobs: () => call<{ jobs: JobStatusDto[] }>('/api/import/jobs'),
  importCancel: (id: number) => call<{ cancelled: boolean }>(`/api/import/jobs/${id}/cancel`, json('POST', {})),
  catalogueRows: (upload_id: string) =>
    call<{ columns: string[]; detected: Record<string, number | null>; rows: CatalogueRow[] }>('/api/import/catalogue/preview', json('POST', { upload_id })),
  catalogueImport: (upload_id: string, rows: number[] | 'all') =>
    call<{ results: ({ index: number; job: JobStatusDto } | { index: number; error: string })[] }>('/api/import/catalogue', json('POST', { upload_id, rows })),
  discover: (q: string, source?: string, page = 1) =>
    call<DiscoverAnswer>(`/api/discover?q=${enc(q)}${source ? `&source=${enc(source)}` : ''}&page=${page}`),
  textsPreview: (m: string, body: Blob | string, name: string, format?: string) =>
    call<TextPreviewDto>(`/api/manuscripts/${enc(m)}/texts/preview?name=${enc(name)}${format ? `&format=${enc(format)}` : ''}`,
      { method: 'POST', headers: { 'content-type': 'text/plain' }, body }),
  textsImport: (m: string, text_id: string, layer: string) =>
    call<{ written: number; unchanged: number }>(`/api/manuscripts/${enc(m)}/texts`, json('POST', { text_id, layer })),
  removePreview: (m: string) => call<RemovePreviewDto>(`/api/manuscripts/${enc(m)}/remove-preview`),
  removeManuscript: (m: string, confirm: string) =>
    call<{ removed: { pages_removed: number } }>(`/api/manuscripts/${enc(m)}?confirm=${enc(confirm)}`, { method: 'DELETE' }),
  chatList: () => call<ChatConversation[]>('/api/chat'),
  chatStatus: () => call<{ queue: ChatJob[]; max_queue: number }>('/api/chat/status'),
  chatMessages: (id: string) => call<ChatMessage[]>(`/api/chat/${enc(id)}`),
  chatSend: (id: string, body: { text: string; page_id: string | null; attach_page: boolean; source: string | null; composition?: string | null; equation?: string | null }) =>
    call<ChatSent>(`/api/chat/${enc(id)}/messages`, json('POST', body)),
};

/** The content-addressed tiles of a page in a list (the same form as `tiles_versioned`), and the plain address. */
export const pageTiles = (p: Pick<Page, 'manuscript' | 'page' | 'image'>) => ({
  versioned: `/tiles/${encodeURIComponent(p.manuscript)}/${encodeURIComponent(p.page)}/${p.image.sha256.slice(0, 12)}`,
  plain: `/iiif/${encodeURIComponent(p.manuscript)}/${encodeURIComponent(p.page)}`,
});

/** Smallest advertised size of an IIIF level-0 image, as a thumbnail URL. */
export function thumbUrl(tilesUrl: string, info: { sizes?: { width: number }[] }): string | null {
  const w = info.sizes?.map((s) => s.width).sort((a, b) => a - b)[0];
  return w ? `${tilesUrl}/full/${w},/0/default.jpg` : null;
}
