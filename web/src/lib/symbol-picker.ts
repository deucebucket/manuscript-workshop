/** Shared symbol search, @-code normalization, and candidate review formatting helpers. */

export interface PickerSymbol {
  key: string;
  label: string;
  aliases?: string[];
  subtitle?: string;
  badge?: string;
  badgeTone?: 'ok' | 'bad' | 'accent' | 'muted';
  thumbUrl?: string | null;
}

/**
 * Normalize a transcription code / @-code / glyph query so `@150`, `@150;`, and `at150` all match each other,
 * while preserving exact tokens like `starter.p`, `sh`, `ch`, `'`.
 */
export function normalizeSymbolToken(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/^@(\d+);?$/, 'at$1')
    .replace(/@(\d+);?/g, 'at$1')
    .replace(/;/g, '')
    .replace(/\s+/g, ' ');
}

/** Return searchable normalized forms for a symbol entry. */
function formsOf(it: PickerSymbol): string[] {
  const out = new Set<string>();
  const add = (s?: string | null) => {
    if (!s) return;
    const raw = s.trim().toLowerCase();
    if (raw) out.add(raw);
    const norm = normalizeSymbolToken(s);
    if (norm) out.add(norm);
    if (norm.startsWith('lig_') && norm.length > 4) out.add(norm.slice(4));
    // Also map `at150` -> `@150` so typing `@15` matches `at150`
    const atMatch = /^at(\d+)$/.exec(norm);
    if (atMatch) out.add(`@${atMatch[1]}`);
  };
  add(it.label);
  for (const a of it.aliases ?? []) add(a);
  return [...out];
}

/**
 * Rank and filter symbols by query:
 * 0 = exact label/alias match
 * 1 = prefix match on label/alias
 * 2 = substring match on label/alias
 * 3 = substring match on subtitle or key
 * -1 = no match
 */
export function matchSymbolScore(it: PickerSymbol, query: string): number {
  const rawQ = query.trim().toLowerCase();
  if (!rawQ) return 0;
  const normQ = normalizeSymbolToken(rawQ);
  const forms = formsOf(it);
  for (const f of forms) {
    if (f === rawQ || f === normQ) return 0;
  }
  for (const f of forms) {
    if (f.startsWith(rawQ) || (normQ && f.startsWith(normQ))) return 1;
  }
  for (const f of forms) {
    if (f.includes(rawQ) || (normQ && f.includes(normQ))) return 2;
  }
  const hay = `${it.subtitle ?? ''} ${it.key}`.toLowerCase();
  const hayNorm = normalizeSymbolToken(hay);
  if (hay.includes(rawQ) || (normQ && hayNorm.includes(normQ))) return 3;
  return -1;
}

export function filterPickerSymbols<T extends PickerSymbol>(items: T[], query: string, limit = 120): T[] {
  const q = query.trim();
  if (!q) return limit > 0 ? items.slice(0, limit) : items;
  const scored: { item: T; score: number; idx: number }[] = [];
  for (let idx = 0; idx < items.length; idx++) {
    const score = matchSymbolScore(items[idx], q);
    if (score >= 0) scored.push({ item: items[idx], score, idx });
  }
  scored.sort((a, b) => a.score - b.score || a.item.label.length - b.item.label.length || a.idx - b.idx);
  const res = scored.map((s) => s.item);
  return limit > 0 ? res.slice(0, limit) : res;
}

/**
 * Format a candidate's `vlm_review` field into clean, human-readable text,
 * suppressing raw JSON dumps and non-actionable placeholder statuses like
 * `{"status": "instrument failed controls; not used"}`.
 */
export function formatAutoReview(raw: unknown): string | null {
  if (raw == null) return null;
  if (typeof raw === 'string') {
    const t = raw.trim();
    if (!t || /instrument failed controls|not used/i.test(t)) return null;
    return t.slice(0, 240);
  }
  if (typeof raw === 'object') {
    const obj = raw as Record<string, unknown>;
    const status = typeof obj.status === 'string' ? obj.status.trim() : '';
    if (status && /instrument failed controls|not used/i.test(status) && Object.keys(obj).length === 1) {
      return null;
    }
    const parts: string[] = [];
    if (typeof obj.verdict === 'string' && obj.verdict.trim()) parts.push(obj.verdict.trim());
    if (typeof obj.summary === 'string' && obj.summary.trim()) parts.push(obj.summary.trim());
    if (typeof obj.note === 'string' && obj.note.trim()) parts.push(obj.note.trim());
    if (!parts.length && status) parts.push(status);
    return parts.length ? parts.join(' · ').slice(0, 240) : null;
  }
  return null;
}
