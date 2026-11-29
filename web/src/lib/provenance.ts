/**
 * Provenance of a reference symbol: where its image comes from, how it is dated, whether the
 * tracing was checked. Read from the symbol's optional `provenance` object. A symbol without
 * one is undated and unverified; nothing is guessed.
 */
import type { Years } from './years';

export interface Provenance {
  citation?: string | null; url?: string | null;
  date_start?: number | null; date_end?: number | null;
  date_basis?: string | null; date_confidence?: 'high' | 'medium' | 'low' | 'none' | string | null; date_source?: string | null;
  /** Whether the symbol is dated before `date_cutoff` (or the configured cutoff year): yes, no or unknown. */
  before_cutoff?: 'yes' | 'no' | 'unknown' | string | null;
  /** The year `before_cutoff` refers to; left out, the configured `date_cutoff` applies. */
  date_cutoff?: number | null;
  licence?: string | null; produced?: string | null;
  verified?: boolean | null; verified_note?: string | null;
  meaning?: string | null; meaning_source?: string | null;
  flags?: string[] | null;
}
export interface HasProvenance { provenance?: Provenance | null }

/** Slider and input bounds for the date range (years; negative is BCE). */
export const DATE_MIN = -500;
export const DATE_MAX = 2000;
/** A one-tap date range for the symbol filters (an extra may offer one: `datePreset`). */
export interface DatePreset { from: number; to: number; label: string }

export interface Span { start: number; end: number }

const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? Math.round(v) : null);

/** The years a symbol is dated to; a single known end stands for both; null when undated. */
export function spanOf(p: Provenance | null | undefined): Span | null {
  if (!p) return null;
  const a = num(p.date_start), b = num(p.date_end);
  if (a === null && b === null) return null;
  const s = a ?? b!, e = b ?? a!;
  return { start: Math.min(s, e), end: Math.max(s, e) };
}

/** The cutoff answer of a record: its year and yes / no / unknown. Older records that store the
 * answer under a key naming the year (`pre<year>`) are read the same way. Null when the record
 * says nothing and no year is known. */
export function cutoffOf(p: Provenance | null | undefined, configured: number | null): { year: number; value: string } | null {
  const rec = (p ?? {}) as Record<string, unknown>;
  if (rec.before_cutoff != null) {
    const y = num(rec.date_cutoff) ?? configured;
    return y === null ? null : { year: y, value: String(rec.before_cutoff) };
  }
  for (const [k, v] of Object.entries(rec)) {
    const m = /^pre[-_]?(\d{3,4})$/.exec(k);
    if (m && v != null) return { year: Number(m[1]), value: String(v) };
  }
  return configured === null ? null : { year: configured, value: 'unknown' };
}

const year = (y: number) => (y < 0 ? `${-y} BCE` : String(y));

/** '1375', '1360–1450', 'c.1250–1500?' (low confidence); null when undated. */
export function dateBadge(p: Provenance | null | undefined): string | null {
  const sp = spanOf(p);
  if (!sp) return null;
  const core = sp.start === sp.end ? year(sp.start) : `${year(sp.start)}–${year(sp.end)}`;
  return p?.date_confidence === 'low' ? `c.${core}?` : core;
}

/** Same shape the equation panel reads for a symbol's date label. */
export function yearsOf(p: Provenance | null | undefined): Years | null {
  const sp = spanOf(p), label = dateBadge(p);
  return sp && label ? { min: sp.start, max: sp.end, label } : null;
}

export interface DateFilter { from: number | null; to: number | null; includeUndated: boolean; verifiedOnly: boolean; showFaulty?: boolean }

/** The flag a provenance audit sets on a tracing found wrong against its source (strokes missing, marks merged or split). */
export const FAULTY_FLAG = 'trace_defect';
/** A tracing known to be wrong: hidden until re-traced unless the viewer asks to see them. */
export const isFaulty = (p: Provenance | null | undefined): boolean => !!p?.flags?.includes(FAULTY_FLAG);

/** The range as (lo, hi): a single given end counts as both ends; null when no range is set. */
export function rangeOf(f: Pick<DateFilter, 'from' | 'to'>): [number, number] | null {
  if (f.from === null && f.to === null) return null;
  const a = f.from ?? f.to!, b = f.to ?? f.from!;
  return [Math.min(a, b), Math.max(a, b)];
}

/** Does a symbol pass? Dated ones when their span overlaps the range; undated ones only if included. */
export function passesFilter(p: Provenance | null | undefined, f: DateFilter): boolean {
  if (!f.showFaulty && isFaulty(p)) return false;
  if (f.verifiedOnly && p?.verified !== true) return false;
  const r = rangeOf(f);
  if (!r) return true;
  const sp = spanOf(p);
  if (!sp) return f.includeUndated;
  return sp.start <= r[1] && sp.end >= r[0];
}

/** Sort key: start, then end; undated last. */
export function compareByDate(a: Provenance | null | undefined, b: Provenance | null | undefined): number {
  const x = spanOf(a), y = spanOf(b);
  if (!x || !y) return x ? -1 : y ? 1 : 0;
  return x.start - y.start || x.end - y.end;
}

/** Only http(s) links are made clickable. */
export const safeUrl = (u: string | null | undefined): string | null => (u && /^https?:\/\//i.test(u.trim()) ? u.trim() : null);
