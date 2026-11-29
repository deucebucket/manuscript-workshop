/**
 * Pure logic of the Add dialog, the job list and the Texts and Remove
 * dialogs: sorting, what a dropped thing is, how events become progress bars,
 * and the preview form. No DOM and no network here, so it is all testable.
 */
import type { WsEvent } from './api';

// ---- natural order -------------------------------------------------------

/** `f2` before `f10`; case-insensitive; digits compare as numbers. */
export function naturalCompare(a: string, b: string): number {
  const ta = a.toLowerCase().match(/\d+|\D+/g) ?? [];
  const tb = b.toLowerCase().match(/\d+|\D+/g) ?? [];
  for (let i = 0; i < Math.min(ta.length, tb.length); i++) {
    const [x, y] = [ta[i], tb[i]];
    if (x === y) continue;
    const nx = /^\d/.test(x), ny = /^\d/.test(y);
    if (nx && ny) {
      const d = BigInt(x) - BigInt(y);
      if (d !== 0n) return d < 0n ? -1 : 1;
      if (x.length !== y.length) return x.length - y.length; // 01 before 001? shorter first
    } else return x < y ? -1 : 1;
  }
  return ta.length - tb.length || (a < b ? -1 : a > b ? 1 : 0);
}

export const naturalSort = <T>(items: T[], key: (t: T) => string = (t) => String(t)): T[] =>
  [...items].sort((p, q) => naturalCompare(key(p), key(q)));

// ---- what was dropped or pasted -----------------------------------------

export type FileKind = 'zip' | 'pdf' | 'image' | 'catalogue';
export interface FileLike { name: string; size: number }

export function fileKind(name: string): FileKind | null {
  const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '';
  if (ext === 'zip') return 'zip';
  if (ext === 'pdf') return 'pdf';
  if (['jpg', 'jpeg', 'png', 'tif', 'tiff'].includes(ext)) return 'image';
  if (['csv', 'tsv', 'tab'].includes(ext)) return 'catalogue';
  return null;
}

export type DropClass =
  | { kind: 'none'; message: string }
  | { kind: 'zip' | 'pdf' | 'catalogue'; files: FileLike[] }
  | { kind: 'images'; files: FileLike[]; skipped: string[] }
  | { kind: 'refused'; message: string };

/**
 * What a set of files is, by the same rules the server applies: one zip, one
 * PDF, one catalogue, or any number of page images. Stray files in a dropped
 * folder (thumbnails databases, notes) are skipped when images are present;
 * a mix of document kinds is refused.
 */
export function classifyFiles(files: FileLike[], maxFiles = 2000): DropClass {
  if (!files.length) return { kind: 'none', message: 'Nothing was dropped.' };
  const base = (f: FileLike) => f.name.split(/[\\/]/).pop() ?? f.name;
  const typed = files.map((f) => ({ f, k: fileKind(base(f)) }));
  const known = typed.filter((t) => t.k);
  const images = known.filter((t) => t.k === 'image');
  const docs = known.filter((t) => t.k !== 'image');
  if (!known.length) return { kind: 'refused', message: 'Only zip, PDF, jpg, png, tif and csv/tsv files can be added.' };
  if (images.length && docs.length) return { kind: 'refused', message: 'Add page images, or one zip, PDF or catalogue: not a mix.' };
  if (docs.length > 1) return { kind: 'refused', message: 'Add one zip, one PDF or one catalogue at a time.' };
  if (docs.length === 1) return { kind: docs[0].k as 'zip' | 'pdf' | 'catalogue', files: [docs[0].f] };
  if (images.length > maxFiles) return { kind: 'refused', message: `At most ${maxFiles} images at a time.` };
  const skipped = typed.filter((t) => !t.k).map((t) => base(t.f));
  return { kind: 'images', files: naturalSort(images.map((t) => t.f), (f) => f.name), skipped };
}

export type LinkClass =
  | { ok: true; url: string; hint: 'manifest' | 'collection' | 'page' }
  | { ok: false; message: string };

/** A pasted link: must be http(s); the hint says what it probably is (the server settles it). */
export function classifyLink(text: string): LinkClass {
  const t = text.trim();
  if (!t) return { ok: false, message: 'Paste a link first.' };
  if (/\s/.test(t)) return { ok: false, message: 'A link has no spaces in it.' };
  let u: URL;
  try { u = new URL(t); } catch { return { ok: false, message: 'That does not look like a link.' }; }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return { ok: false, message: 'Only http and https links work.' };
  const path = u.pathname.toLowerCase();
  const last = path.split('/').pop() ?? '';
  const hint = u.searchParams.has('manifest') || /^manifest(\.json(ld)?)?$/.test(last) ? 'manifest'
    : path.includes('collection') ? 'collection' : 'page';
  return { ok: true, url: u.toString(), hint };
}

/** What the pasted text field and the drop zone hand over: a link, or something that is not. */
export function looksLikePath(text: string): boolean {
  return /^(\/|~|[A-Za-z]:[\\/]|\.\.?[\\/])/.test(text.trim());
}

// ---- progress from events ------------------------------------------------

export type JobState = 'queued' | 'running' | 'done' | 'failed' | 'cancelled';
export interface JobView {
  id: number; slug: string; title: string; state: JobState; phase: string;
  done: number; total: number; error: string | null;
}
export type Jobs = Record<number, JobView>;

/** A job as `GET /api/import/jobs` returns it. */
export interface JobStatusDto {
  id: number; slug: string; title: string; state: JobState; phase: string; done: number; total: number; error: string | null;
}

export const jobFromStatus = (j: JobStatusDto): JobView => ({
  id: j.id, slug: j.slug, title: j.title, state: j.state, phase: j.phase, done: j.done, total: j.total, error: j.error ?? null,
});

export function seedJobs(list: JobStatusDto[]): Jobs {
  return Object.fromEntries(list.map((j) => [j.id, jobFromStatus(j)]));
}

const blank = (id: number, slug: string): JobView => ({ id, slug, title: slug, state: 'running', phase: 'pages', done: 0, total: 0, error: null });

/**
 * Fold one event into the job table (returns a new table, or the same one if
 * the event is not about imports). Events may arrive out of order or repeat
 * (a reconnect replays the log), so a finished job never goes back to running
 * and counts never go down.
 */
export function reduceJobs(jobs: Jobs, e: WsEvent): Jobs {
  const p = e.payload ?? {};
  const id = typeof p.job === 'number' ? p.job : null;
  if (id === null || !e.kind.startsWith('import.')) return jobs;
  const cur = jobs[id] ?? blank(id, String(p.slug ?? ''));
  let next: JobView = cur;
  switch (e.kind) {
    case 'import.requested':
      next = { ...cur, slug: p.slug ?? cur.slug, title: p.title ?? cur.title };
      break;
    case 'import.progress':
      if (isFinished(cur)) return jobs;
      next = { ...cur, slug: p.slug ?? cur.slug, state: 'running', phase: String(p.phase ?? cur.phase),
        done: Math.max(cur.done, Number(p.done ?? 0)), total: Math.max(cur.total, Number(p.total ?? 0)) };
      break;
    case 'import.done': {
      const pages = Number(p.pages ?? cur.total);
      next = { ...cur, slug: p.slug ?? cur.slug, state: 'done', phase: 'done', done: pages, total: pages, error: null };
      break;
    }
    case 'import.failed':
      next = { ...cur, slug: p.slug ?? cur.slug, state: p.cancelled ? 'cancelled' : 'failed', phase: p.cancelled ? 'cancelled' : 'failed', error: String(p.error ?? 'failed') };
      break;
    default:
      return jobs;
  }
  return { ...jobs, [id]: next };
}

export const isFinished = (j: JobView): boolean => j.state === 'done' || j.state === 'failed' || j.state === 'cancelled';

/** 0-100 for a progress bar; null when the size is not known yet. */
export function percent(j: JobView): number | null {
  if (j.state === 'done') return 100;
  if (j.total <= 0) return null;
  return Math.min(100, Math.floor((j.done * 100) / j.total));
}

/** Short words under the bar. */
export function jobLabel(j: JobView): string {
  switch (j.state) {
    case 'queued': return 'Waiting its turn';
    case 'done': return `Done: ${j.done} page${j.done === 1 ? '' : 's'}`;
    case 'failed': return `Failed: ${j.error ?? 'unknown error'}`;
    case 'cancelled': return 'Cancelled';
    default:
      return j.phase === 'tiles' ? `Preparing zoom images ${j.done}/${j.total}`
        : j.total > 0 ? `Copying pages ${j.done}/${j.total}` : 'Starting';
  }
}

/** Jobs to show, newest first: everything unfinished, and finished ones until dismissed. */
export function visibleJobs(jobs: Jobs, dismissed: Set<number> = new Set()): JobView[] {
  return Object.values(jobs).filter((j) => !isFinished(j) || !dismissed.has(j.id)).sort((a, b) => b.id - a.id);
}

/** A manuscript slug whose job just started producing pages and is not in the list yet. */
export function newSlugs(jobs: Jobs, known: string[]): string[] {
  const have = new Set(known);
  return [...new Set(Object.values(jobs).filter((j) => j.slug && j.done > 0 && !have.has(j.slug)).map((j) => j.slug))];
}

// ---- the preview form ----------------------------------------------------

export interface PlanMeta {
  title?: string | null; shelfmark?: string | null; institution?: string | null; date?: string | null;
  licence?: string | null; attribution?: string | null; source_url?: string | null;
}
export interface PlanPageView { label: string; width: number | null; height: number | null; thumb: string | null }
export interface PlanViewDto {
  kind: string; importable: boolean; input: string; metadata: PlanMeta; page_count: number;
  pages: PlanPageView[]; warnings: string[]; duplicate_of: string | null;
  collection_entries: { label: string; manifest_url: string }[];
}

export interface FormState { title: string; shelfmark: string; institution: string; date: string; allowDuplicate: boolean }

export function formFromPlan(plan: PlanViewDto): FormState {
  const m = plan.metadata;
  return { title: m.title ?? '', shelfmark: m.shelfmark ?? '', institution: m.institution ?? '', date: m.date ?? '', allowDuplicate: false };
}

/**
 * The edits to send: only fields the person changed (an empty field keeps what the
 * source said). Licence and attribution are never editable here, and always kept.
 */
export function editsFromForm(form: FormState, plan: PlanViewDto): Record<string, string | boolean> {
  const orig = formFromPlan(plan);
  const out: Record<string, string | boolean> = {};
  for (const k of ['title', 'shelfmark', 'institution', 'date'] as const) {
    const v = form[k].trim();
    if (v && v !== orig[k].trim()) out[k] = v;
  }
  if (form.allowDuplicate) out.allow_duplicate = true;
  return out;
}

/** Why Start is disabled, or null when it can go. */
export function startBlocker(form: FormState, plan: PlanViewDto): string | null {
  if (!plan.importable) return plan.kind === 'iiif_collection' || plan.kind === 'catalogue'
    ? 'This lists several manuscripts: choose one of them.' : 'This cannot be imported directly.';
  if (plan.page_count === 0 && plan.kind !== 'iiif_manifest') return 'There are no pages to import.';
  if (plan.duplicate_of && !form.allowDuplicate) return `Already in the library as ${plan.duplicate_of}.`;
  return null;
}

/** Licence and attribution are always shown, with a plain statement when the source gave none. */
export const licenceLine = (m: PlanMeta): string => m.licence?.trim() || 'No licence stated by the source';
export const attributionLine = (m: PlanMeta): string => m.attribution?.trim() || 'No attribution stated by the source';

// ---- texts and removal ---------------------------------------------------

export const validLayerName = (s: string): boolean => /^[A-Za-z0-9._:-]{1,128}$/.test(s) && !s.includes('@');

export interface TextPreviewDto {
  format: string; pages: number; lines: number; text_id: string; warnings: string[];
  alignment: { matches: [number, string][]; method: string; unmatched_parsed: number[]; unmatched_pages: string[] };
  sample: { index: number; id: string | null; lines: number; boxes: number; matched_to: string | null; sample: string[] }[];
}

export const textSummary = (p: TextPreviewDto): string =>
  `${p.format}: ${p.pages} page${p.pages === 1 ? '' : 's'}, ${p.lines} line${p.lines === 1 ? '' : 's'}; ` +
  `${p.alignment.matches.length} matched to the manuscript (by ${p.alignment.method})`;

export const canImportText = (p: TextPreviewDto | null, layer: string): boolean =>
  !!p && p.alignment.matches.length > 0 && validLayerName(layer);

/** A layer name suggested from a file name: `my notes.txt` becomes `my-notes`. */
export function suggestLayer(fileName: string): string {
  const stem = fileName.replace(/\.[^.]*$/, '').replace(/[^A-Za-z0-9._:-]+/g, '-').replace(/^-+|-+$/g, '');
  return (stem || 'transcription').slice(0, 64);
}

export interface RemovePreviewDto {
  slug: string; title: string; pages: number; will_remove: string[];
  references_left: { annotations: number; records: number; measurements: number };
  references_note: string; importing: boolean; confirm: string;
}

/** The sentence that says what stays behind. */
export function referencesLine(r: RemovePreviewDto['references_left']): string {
  const parts = [
    r.annotations && `${r.annotations} note${r.annotations === 1 ? '' : 's'}`,
    r.records && `${r.records} record${r.records === 1 ? '' : 's'} (findings, texts, symbols)`,
    r.measurements && `${r.measurements} measurement${r.measurements === 1 ? '' : 's'}`,
  ].filter(Boolean);
  return parts.length ? `Still pointing at it, and kept in the database: ${parts.join(', ')}.` : 'Nothing else points at it.';
}

export function humanSize(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = n / 1024, i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}
