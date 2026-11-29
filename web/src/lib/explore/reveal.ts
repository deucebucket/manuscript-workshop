/** Comparing a reader's answer with the transcription, other notes and counts. Pure functions. */
import type { TextLine } from '../api';
import type { Crop } from './types';

export interface Pt { x: number; y: number }

export function inCrop(p: Pt, c: Crop): boolean {
  return p.x >= c.x && p.x <= c.x + c.w && p.y >= c.y && p.y <= c.y + c.h;
}

/** Lines whose box centre lies inside the crop, top to bottom. */
export function linesInCrop(lines: TextLine[], c: Crop): TextLine[] {
  return lines
    .filter((l) => l.box && inCrop({ x: l.box.x + l.box.w / 2, y: l.box.y + l.box.h / 2 }, c))
    .sort((a, b) => a.box!.y - b.box!.y);
}

/**
 * The letters of a highlight. Only one character class of ASCII letters is accepted (`[ktpf]`):
 * records are shared, so a general regular expression from data is never compiled.
 */
export function highlightLetters(pattern: string | null | undefined): Set<string> | null {
  if (!pattern || !/^\[[A-Za-z]{1,62}\]$/.test(pattern)) return null;
  return new Set(pattern.slice(1, -1));
}

/** Number of highlighted letters across the lines' text (an unsupported pattern counts nothing). */
export function countMatches(lines: TextLine[], pattern: string): number {
  const set = highlightLetters(pattern);
  if (!set) return 0;
  return lines.reduce((n, l) => n + [...l.text].filter((c) => set.has(c)).length, 0);
}

/** Split a line into plain and highlighted parts for display. */
export function highlightParts(text: string, pattern: string | undefined): { t: string; hit: boolean }[] {
  const set = highlightLetters(pattern);
  if (!set) return [{ t: text, hit: false }];
  const out: { t: string; hit: boolean }[] = [];
  for (const c of text) {
    const hit = set.has(c), last = out[out.length - 1];
    if (last && last.hit === hit) last.t += c; else out.push({ t: c, hit });
  }
  return out;
}

/** Where each line starts: the left end of its box, half way down. */
export function lineStarts(lines: TextLine[]): (Pt & { label: string })[] {
  return lines.filter((l) => l.box).map((l) => ({ x: l.box!.x, y: l.box!.y + l.box!.h / 2, label: l.text.split(/\s+/)[0] ?? '' }));
}

export interface Match { matched: [number, number][]; missed: number[]; extra: number[] }

/**
 * Pair taps with reference points, nearest first, within `radius` (a fraction of the crop's
 * diagonal, measured in page pixels so wide and tall crops are treated alike).
 */
export function matchPoints(taps: Pt[], refs: Pt[], c: Crop, aspect: number, radius = 0.08): Match {
  const dx = (a: Pt, b: Pt) => (a.x - b.x) * aspect, dy = (a: Pt, b: Pt) => a.y - b.y;
  const diag = Math.hypot(c.w * aspect, c.h);
  const pairs: [number, number, number][] = [];
  taps.forEach((t, i) => refs.forEach((r, j) => {
    const d = Math.hypot(dx(t, r), dy(t, r)) / diag;
    if (d <= radius) pairs.push([d, i, j]);
  }));
  pairs.sort((a, b) => a[0] - b[0]);
  const usedT = new Set<number>(), usedR = new Set<number>(), matched: [number, number][] = [];
  for (const [, i, j] of pairs) {
    if (usedT.has(i) || usedR.has(j)) continue;
    usedT.add(i); usedR.add(j); matched.push([i, j]);
  }
  return {
    matched,
    missed: refs.map((_, j) => j).filter((j) => !usedR.has(j)),
    extra: taps.map((_, i) => i).filter((i) => !usedT.has(i)),
  };
}

/** A calm sentence comparing two counts. The reference is not treated as the truth. */
export function countSentence(mine: number, ref: number, what: string): string {
  if (mine === ref) return `Same number: you and the ${what} both say ${ref}.`;
  const d = Math.abs(mine - ref);
  const more = mine > ref ? 'more' : 'fewer';
  return `You counted ${d} ${more} than the ${what} (${mine} vs ${ref}). A gap is information: it usually means the two of you drew the line between "one thing" and "two things" in a different place.`;
}
