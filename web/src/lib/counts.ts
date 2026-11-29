import type { CountsExport } from './api';

/** A page counts as done when no configured field is missing. */
export const isCounted = (row: CountsExport['pages'][number]) => row.missing.length === 0;

/** Next page after `current` (wrapping) that still has a missing field, or null if none. */
export function nextUncounted(exp: CountsExport, current: string | null): string | null {
  const rows = exp.pages;
  if (exp.fields.length === 0 || rows.length === 0) return null;
  const start = rows.findIndex((r) => r.page === current);
  for (let i = 1; i <= rows.length; i++) {
    const r = rows[(start + i + rows.length) % rows.length];
    if (!isCounted(r)) return r.page;
  }
  return null;
}

/** "bud_count" -> "bud count". */
export const fieldLabel = (f: string) => f.replace(/[_-]+/g, ' ');

/** Clamp a typed value to a whole number >= 0; empty text means "no count". */
export function parseCount(text: string): number | null | undefined {
  const t = text.trim();
  if (t === '') return null;
  if (!/^\d{1,7}$/.test(t)) return undefined; // not valid: caller keeps the old value
  return Math.min(Number(t), 1_000_000);
}

/** "Leaves per vine!" -> "leaves_per_vine"; unique against `taken` by suffixing _2, _3... */
export function fieldId(name: string, taken: string[]): string {
  const base = name.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 40) || 'field';
  let id = base, n = 2;
  while (taken.includes(id)) id = `${base}_${n++}`;
  return id;
}

/** "Counts › Roots" or "Counts > Roots" -> ["Counts", "Roots"]. */
export const parseGroup = (s: string) => s.split(/[›>/]/).map((x) => x.trim()).filter(Boolean).slice(0, 4);

/** "y g, y" -> ["y","g","y"]. */
export const parseSequence = (s: string) => s.split(/[\s,;]+/).map((x) => x.trim()).filter(Boolean);

/** "y=yellow, g=green" -> {y: "yellow", g: "green"}. */
export function parseLegend(s: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of s.split(/[,;\n]+/)) {
    const [k, ...v] = part.split(/[=:]/);
    if (k?.trim() && v.join('=').trim()) out[k.trim()] = v.join('=').trim();
  }
  return out;
}
export const formatLegend = (l: Record<string, string>) => Object.entries(l).map(([k, v]) => `${k}=${v}`).join(', ');
