/** Finding concept terms in text, for tap-to-explain. */
import type { Concept } from './types';

export interface Matcher { rx: RegExp | null; byTerm: Map<string, string> }

const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/**
 * One regex over every term (longest first, whole words). Case-insensitive unless the concept
 * says `case: true` (then the term must match exactly, e.g. "TEI" but not "tei").
 */
export function buildMatcher(concepts: Concept[]): Matcher {
  const byTerm = new Map<string, string>();
  const parts: string[] = [];
  const terms = concepts.flatMap((c) => c.data.terms.map((t) => ({ t: t.trim(), key: c.key, cs: !!c.data.case }))).filter((x) => x.t);
  terms.sort((a, b) => b.t.length - a.t.length);
  for (const { t, key, cs } of terms) {
    const k = cs ? t : t.toLowerCase();
    if (byTerm.has(k)) continue;
    byTerm.set(k, key);
    parts.push(esc(t));   // the regex is case-insensitive; keyFor rejects a wrong-case hit on a case-sensitive term
  }
  if (!parts.length) return { rx: null, byTerm };
  return { rx: new RegExp(`(?<![\\p{L}\\p{N}])(?:${parts.join('|')})(?![\\p{L}\\p{N}])`, 'giu'), byTerm };
}

/** Concept key for a matched string. */
export function keyFor(m: Matcher, s: string): string | null {
  const exact = m.byTerm.get(s);
  if (exact) return exact;
  const low = s.toLowerCase();
  // A lower-case key exists only for case-insensitive terms.
  return m.byTerm.get(low) ?? null;
}

/** All matches in a text: [start, end, concept key]. */
export function findTerms(m: Matcher, text: string): [number, number, string][] {
  if (!m.rx) return [];
  const out: [number, number, string][] = [];
  m.rx.lastIndex = 0;
  for (const x of text.matchAll(m.rx)) {
    const key = keyFor(m, x[0]);
    if (key) out.push([x.index!, x.index! + x[0].length, key]);
  }
  return out;
}

/** The concept whose term covers character `offset` of `text`, if any. */
export function termAt(m: Matcher, text: string, offset: number): string | null {
  for (const [a, b, k] of findTerms(m, text)) if (offset >= a && offset <= b) return k;
  return null;
}
