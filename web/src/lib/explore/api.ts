/** Explore mode API calls, a small offline cache, and the knowledge-base lookup. */
import { api, ApiError, type Finding, type NewAnnotation, type Annotation } from '../api';
import type { NoteRow } from './progress';
import type { Concept, ConceptData, Idea, IdeaData, Task, Use } from './types';
import type { TraceSubmission } from './trace';

const enc = encodeURIComponent;

async function call<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  if (!res.ok) {
    let code = 'error', msg = `${res.status} ${res.statusText}`;
    try { const j = await res.json(); code = j.error ?? code; msg = j.message ?? j.error ?? msg; } catch { /* not JSON */ }
    throw new ApiError(res.status, code, msg);
  }
  return (res.status === 204 ? undefined : res.json()) as Promise<T>;
}
const put = (body: unknown): RequestInit => ({ method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

/** localStorage, never throwing (private windows, blocked storage). */
export const store = {
  get<T>(k: string): T | null { try { const v = localStorage.getItem(k); return v ? (JSON.parse(v) as T) : null; } catch { return null; } },
  set(k: string, v: unknown) { try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* no storage */ } },
  del(k: string) { try { localStorage.removeItem(k); } catch { /* no storage */ } },
};

/** Fetch, and keep the last good answer so the screen still works offline. */
async function cached<T>(key: string, f: () => Promise<T>): Promise<T> {
  try { const v = await f(); store.set(`ws-explore-cache:${key}`, v); return v; }
  catch (e) { const v = store.get<T>(`ws-explore-cache:${key}`); if (v !== null) return v; throw e; }
}

const base = (m: string) => `/api/manuscripts/${enc(m)}/explore`;

export const xapi = {
  tasks: (m: string) => cached(`${m}:tasks`, () => call<Task[]>(`${base(m)}/tasks`)),
  concepts: (m: string) => cached(`${m}:concepts`, () => call<Concept[]>(`${base(m)}/concepts`)),
  ideas: (m: string) => cached(`${m}:ideas`, () => call<Idea[]>(`${base(m)}/ideas`)),
  uses: (m: string) => cached(`${m}:uses`, () => call<Use[]>(`${base(m)}/uses`)),
  /** Tracings saved so far (no strokes): for progress. */
  traces: (m: string) => cached(`${m}:traces`, () => call<TraceSubmission[]>(`${base(m)}/trace-submissions`)),
  putIdea: (m: string, key: string, d: IdeaData) => call<Idea>(`${base(m)}/ideas/${enc(key)}`, put(d)),
  deleteIdea: (m: string, key: string) => call<void>(`${base(m)}/ideas/${enc(key)}`, { method: 'DELETE' }),
  notes: (m: string) => cached(`${m}:notes`, () => call<{ notes: NoteRow[] }>(api.notesExportUrl(m)).then((r) => r.notes)),
};

// ------------------------------------------------------------------ outbox

/** Annotations that could not be saved (offline) wait here and are sent when the network is back. */
interface Pending { m: string; p: string; a: NewAnnotation; ts: number }
const OUTBOX = 'ws-explore-outbox';

export function pendingCount(): number { return store.get<Pending[]>(OUTBOX)?.length ?? 0; }

/** Save an annotation now, or queue it if the network is down. Returns null when queued. */
export async function saveAnnotation(m: string, p: string, a: NewAnnotation): Promise<Annotation | null> {
  try { return await api.create(m, p, a); }
  catch (e) {
    if (e instanceof ApiError) throw e;      // the server answered: a real error, not offline
    store.set(OUTBOX, [...(store.get<Pending[]>(OUTBOX) ?? []), { m, p, a, ts: Date.now() }]);
    return null;
  }
}

/** Send what is queued; keeps what still fails. Returns how many were sent. */
export async function flushOutbox(): Promise<number> {
  const q = store.get<Pending[]>(OUTBOX) ?? [];
  const left: Pending[] = [];
  let sent = 0;
  for (const x of q) {
    try { await api.create(x.m, x.p, x.a); sent++; }
    catch (e) { if (!(e instanceof ApiError && e.status >= 400 && e.status < 500)) left.push(x); }
  }
  if (left.length) store.set(OUTBOX, left); else store.del(OUTBOX);
  return sent;
}

// ------------------------------------------------------------------ trace outbox

/** Tracings that could not be sent (offline) wait here. */
const TRACE_OUTBOX = 'ws-explore-trace-outbox';
export const pendingTraces = (): number => store.get<{ m: string; body: unknown }[]>(TRACE_OUTBOX)?.length ?? 0;
const postTraceNow = (m: string, body: unknown) => call<TraceSubmission>(`${base(m)}/trace-submissions`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

/** Save a tracing; queue it on a network failure (returns null). A server refusal throws. */
export async function saveTrace(m: string, body: unknown): Promise<TraceSubmission | null> {
  try { return await postTraceNow(m, body); }
  catch (e) {
    if (e instanceof ApiError) throw e;
    store.set(TRACE_OUTBOX, [...(store.get<{ m: string; body: unknown }[]>(TRACE_OUTBOX) ?? []), { m, body }]);
    return null;
  }
}

/** Send queued tracings; keeps those that still fail for network reasons. */
export async function flushTraces(): Promise<number> {
  const q = store.get<{ m: string; body: unknown }[]>(TRACE_OUTBOX) ?? [];
  const left: typeof q = [];
  let sent = 0;
  for (const x of q) {
    try { await postTraceNow(x.m, x.body); sent++; }
    catch (e) { if (!(e instanceof ApiError && e.status >= 400 && e.status < 500)) left.push(x); }
  }
  if (left.length) store.set(TRACE_OUTBOX, left); else store.del(TRACE_OUTBOX);
  return sent;
}

// ------------------------------------------------------------------ knowledge base

export interface KbHit { key: string; title: string; snippet: string; status: string | null; source: string | null; round: string | null }

const STOP = new Set('a an and are as at be but by can could do does for from had has have i if in into is it its maybe me might my no not of on or so some that the their them then there these they this those to too was we were what when where which who why will with would you your about like just really think'.split(' '));

export function words(q: string): string[] {
  return [...new Set(q.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((w) => w.length > 2 && !STOP.has(w)))];
}

/** Score findings by how many of the query's words they contain (title words count double). */
export function rankFindings(fs: Finding[], q: string, limit = 6): KbHit[] {
  const ws = words(q);
  if (!ws.length) return [];
  return fs
    .map((f) => {
      const title = f.data.title.toLowerCase(), hay = `${f.data.body} ${f.data.tags.join(' ')}`.toLowerCase();
      const score = ws.reduce((s, w) => s + (title.includes(w) ? 2 : 0) + (hay.includes(w) ? 1 : 0), 0);
      return { f, score };
    })
    .filter((x) => x.score >= Math.min(2, ws.length))
    .sort((a, b) => b.score - a.score || a.f.key.localeCompare(b.f.key))
    .slice(0, limit)
    .map(({ f }) => ({
      key: f.key, title: f.data.title, snippet: f.data.body.replace(/[*#`|]/g, '').replace(/\s+/g, ' ').slice(0, 240),
      status: f.data.status ?? null, source: f.data.source, round: f.data.round,
    }));
}

/**
 * What is already known about a question. Uses the research knowledge-base API when the server
 * has one; until then, ranks the manuscript's findings (rounds, prior research, ideas) by words.
 * TODO(kb): the KB endpoint is being built in parallel; adjust the path/shape when it lands.
 */
export async function kbSearch(m: string, q: string): Promise<{ hits: KbHit[]; via: 'kb' | 'findings' }> {
  try {
    const r = await call<{ hits?: KbHit[] } | KbHit[]>(`/api/manuscripts/${enc(m)}/kb/search?q=${enc(q)}`);
    const hits = Array.isArray(r) ? r : r.hits ?? [];
    return { hits, via: 'kb' };
  } catch { /* no KB yet: fall back */ }
  const fs = await cached(`${m}:findings`, () => api.findings(m));
  return { hits: rankFindings(fs, q), via: 'findings' };
}

/** Findings by key (for a task's cited reading list). */
export async function findingsByKey(m: string, keys: string[]): Promise<Finding[]> {
  if (!keys.length) return [];
  const fs = await cached(`${m}:findings`, () => api.findings(m));
  return keys.map((k) => fs.find((f) => f.key === k)).filter((f): f is Finding => !!f);
}

export type { ConceptData };
