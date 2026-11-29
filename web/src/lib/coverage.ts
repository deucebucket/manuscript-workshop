/**
 * Which characters a font really has, so text never falls back to another font silently: a character the font
 * lacks is drawn as a visible "?" box instead, and characters the font only borrows are tinted.
 */
import type { Seg } from './glyphs';

/** Most code points a font can map (Unicode), and so the most this parser will ever visit. */
const MAX_CODEPOINTS = 0x110000;

/**
 * The code points a TTF/OTF maps to a glyph (cmap formats 4 and 12); null if the file cannot be read (woff2, ...)
 * or is not well formed. The parser is defensive: every count and offset is checked against the bytes actually
 * there, segments and groups must be in order and not overlap, and the work is capped, so a crafted font
 * cannot make it loop for long or read outside the file.
 */
export function parseCmap(buf: ArrayBuffer): Set<number> | null {
  try {
    const len = buf.byteLength;
    if (len < 12) return null;
    const v = new DataView(buf);
    const tag = (o: number) => String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3));
    if (!['\0\u0001\0\0', 'true', 'OTTO'].includes(tag(0))) return null;
    const numTables = v.getUint16(4);
    if (12 + numTables * 16 > len) return null;
    let cmap = -1, cmapLen = 0;
    for (let i = 0; i < numTables; i++) {
      if (tag(12 + i * 16) !== 'cmap') continue;
      cmap = v.getUint32(12 + i * 16 + 8); cmapLen = v.getUint32(12 + i * 16 + 12);
    }
    if (cmap < 0 || cmap + 4 > len || cmapLen < 4 || cmap + cmapLen > len) return null;
    const nRec = v.getUint16(cmap + 2);
    if (4 + nRec * 8 > cmapLen) return null;
    const recs = Array.from({ length: nRec }, (_, i) => ({ p: v.getUint16(cmap + 4 + i * 8), e: v.getUint16(cmap + 6 + i * 8), o: v.getUint32(cmap + 8 + i * 8) }));
    const rank = (r: { p: number; e: number }) => (r.p === 3 && r.e === 10 ? 0 : r.p === 0 ? 1 : r.p === 3 && r.e === 1 ? 2 : 9);
    const best = [...recs].sort((a, b) => rank(a) - rank(b))[0];
    if (!best || rank(best) === 9 || best.o < 4 || best.o + 4 > cmapLen) return null;
    const base = cmap + best.o, end = cmap + cmapLen;   // the subtable must lie inside the cmap table
    const out = new Set<number>();
    let work = 0;
    const tick = (n = 1) => { work += n; return work <= MAX_CODEPOINTS * 2; };
    const fmt = v.getUint16(base);
    if (fmt === 4) {
      const tableLen = v.getUint16(base + 2);
      const segs = v.getUint16(base + 6) / 2;
      if (!Number.isInteger(segs) || segs < 1 || 16 + segs * 8 > tableLen || base + tableLen > end) return null;
      const endA = base + 14, startA = endA + segs * 2 + 2, deltaA = startA + segs * 2, rangeA = deltaA + segs * 2;
      const limit = base + tableLen;
      let prevEnd = -1;
      for (let s = 0; s < segs; s++) {
        const e = v.getUint16(endA + s * 2), b = v.getUint16(startA + s * 2), d = v.getInt16(deltaA + s * 2), ro = v.getUint16(rangeA + s * 2);
        if (b > e || b <= prevEnd) return null;   // out of order, overlapping, or backwards
        prevEnd = e;
        if (!tick(e - b + 1)) return null;
        for (let c = b; c <= e && c !== 0xffff; c++) {
          let g: number;
          if (ro === 0) g = (c + d) & 0xffff;
          else {
            const a = rangeA + s * 2 + ro + (c - b) * 2;
            if (ro % 2 || a < rangeA || a + 2 > limit) return null;   // an offset that leaves the table
            g = v.getUint16(a);
            if (g) g = (g + d) & 0xffff;
          }
          if (g) out.add(c);
        }
      }
    } else if (fmt === 12) {
      const tableLen = v.getUint32(base + 4), n = v.getUint32(base + 12);
      if (n > 0x10000 || 16 + n * 12 > tableLen || base + tableLen > end) return null;
      let prevEnd = -1;
      for (let i = 0; i < n; i++) {
        const o = base + 16 + i * 12, a = v.getUint32(o), b = v.getUint32(o + 4), g = v.getUint32(o + 8);
        if (a > b || b > 0x10ffff || a <= prevEnd) return null;
        prevEnd = b;
        if (!tick(b - a + 1)) return null;
        for (let c = a; c <= b; c++) if (g + (c - a) > 0) out.add(c);
      }
    } else return null;
    return out;
  } catch { return null; }
}

export type Kind = 'ok' | 'missing' | 'borrowed';
export interface Run { t: string; low: boolean; title: string | null; kind: Kind; flags?: string[] }

/** Characters that are not letters of the writing: spaces and ASCII punctuation are never checked. */
const SKIP = /^[\s\x00-\x2f\x3a-\x40\x5b-\x60\x7b-\x7f]$/;

/** Text segments as runs: each missing character on its own (drawn as "?"), borrowed ones on their own (tinted). */
export function toRuns(segs: Seg[], covered: Set<number> | null, borrowed: Set<number>): Run[] {
  const out: Run[] = [];
  for (const s of segs) {
    let buf = '';
    const flush = () => { if (buf) out.push(s.flags ? { t: buf, low: s.low, title: s.title, kind: 'ok', flags: s.flags } : { t: buf, low: s.low, title: s.title, kind: 'ok' }); buf = ''; };
    for (const ch of s.t) {
      const cp = ch.codePointAt(0)!;
      const missing = covered !== null && !SKIP.test(ch) && !covered.has(cp);
      if (missing) { flush(); out.push({ t: ch, low: s.low, title: `U+${cp.toString(16).toUpperCase().padStart(4, '0')} is not in this font`, kind: 'missing' }); }
      else if (borrowed.has(cp)) { flush(); out.push({ t: ch, low: s.low, title: 'borrowed: this scribe never wrote this letter', kind: 'borrowed' }); }
      else buf += ch;
    }
    flush();
  }
  return out;
}

export const codePoints = (s: string | null | undefined): Set<number> => new Set(Array.from(s ?? '').map((c) => c.codePointAt(0)!));
