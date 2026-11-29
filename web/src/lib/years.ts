/**
 * Dates of reference symbols, from their tags (`date: …`, `year: …`, `years: …`).
 *
 * Understands plain years ("1253", "c. 700 CE"), ranges ("1391-1430", "c. 150-800 CE"),
 * centuries ("14th c.", "c. 13th-15th c.", "1st c. BCE"), and a cutoff flag "[before <year>: yes|no]"
 * (also written "[pre<year>: …]").
 * Text that says the date is unknown ("undated", "not verified", "no calendar date",
 * "not a dated …") gives no years; then only the yes/no cutoff flag is used. Nothing is guessed
 * from style names (Gothic, Romanesque, …).
 */
export interface Years { min: number | null; max: number | null; label: string }

const UNDATED = /\b(undated|not verified|no calendar date|not a dated|not checked|not recorded)\b/i;

function centuryRange(n: number, bce: boolean): [number, number] {
  return bce ? [-n * 100, -(n - 1) * 100 - 1] : [(n - 1) * 100, n * 100 - 1];
}

export function parseYears(text: string): Years | null {
  const t = text.trim();
  if (!t) return null;
  const FLAG = /\b(?:pre-?|before\s+)(\d{3,4})\s*:\s*(yes|no|true|false|unverified|unknown)\b/i;
  const fm = FLAG.exec(t);
  const cut = fm ? Number(fm[1]) : null;
  const flag = fm?.[2]?.toLowerCase() ?? null;
  const body = t.replace(/\[[^\]]*\]/g, ' ').replace(new RegExp(FLAG.source, 'gi'), ' ');
  let lo = Infinity, hi = -Infinity;
  const take = (a: number, b: number) => { lo = Math.min(lo, a, b); hi = Math.max(hi, a, b); };
  if (!UNDATED.test(body)) {
    const bce = /\bBCE?\b/i.test(body);
    // centuries: "13th-15th c.", "14th c.", "5th-11th c."
    for (const m of body.matchAll(/(\d{1,2})(?:st|nd|rd|th)(?:\s*[-–]\s*(\d{1,2})(?:st|nd|rd|th))?\s*(?:-\s*)?c(?:\.|entur(?:y|ies))(\s*BCE?\b)?/gi)) {
      const thisBce = !!m[3];   // BCE belongs to the century it follows ("1st c. BCE … to 15th c.")
      const a = centuryRange(Number(m[1]), thisBce), b = centuryRange(Number(m[2] ?? m[1]), thisBce);
      take(Math.min(a[0], b[0]), Math.max(a[1], b[1]));
    }
    const noCenturies = body.replace(/\d{1,2}(?:st|nd|rd|th)/gi, ' ');
    // ranges "1391-1430", "150-800 CE", "1881/83"
    for (const m of noCenturies.matchAll(/\b(\d{2,4})\s*(?:[-–]|\/)\s*(\d{2,4})\b/g)) {
      let a = Number(m[1]), b = Number(m[2]);
      if (b < a && m[2].length < m[1].length) b = Number(m[1].slice(0, m[1].length - m[2].length) + m[2]);   // 1881/83
      if (a >= 30 && b >= a && b <= 2100) take(bce ? -b : a, bce ? -a : b);
    }
    // single years of 3-4 digits (not part of a range already taken)
    for (const m of noCenturies.replace(/\b\d{2,4}\s*(?:[-–]|\/)\s*\d{2,4}\b/g, ' ').matchAll(/\b(\d{3,4})\b/g)) {
      const y = Number(m[1]);
      if (y >= 100 && y <= 2100) take(bce ? -y : y, bce ? -y : y);
    }
  }
  if (lo !== Infinity) return { min: lo, max: hi, label: lo === hi ? fmt(lo) : `${fmt(lo)}–${fmt(hi)}` };
  if (cut !== null && (flag === 'yes' || flag === 'true')) return { min: null, max: cut - 1, label: `before ${cut}` };
  if (cut !== null && (flag === 'no' || flag === 'false')) return { min: cut, max: null, label: `${cut} or later` };
  return null;
}

const fmt = (y: number) => (y < 0 ? `${-y} BCE` : String(y));

/** Years of a symbol from its tags (`years:` / `year:` win over `date:`). */
export function yearsOfTags(tags: string[]): Years | null {
  const pick = (k: string) => tags.find((t) => t.toLowerCase().startsWith(`${k}:`))?.slice(k.length + 1).trim();
  const exact = pick('years') ?? pick('year');
  return (exact ? parseYears(exact) : null) ?? (pick('date') ? parseYears(pick('date')!) : null);
}

/**
 * Keep a symbol for "before `before`" / "after `after`": it is in use before the year when its
 * earliest date is earlier, and after the year when its latest date is later. A symbol whose
 * known bound does not decide it (e.g. "before 1450" asked about 1391) is left out.
 */
export function passes(y: Years | null, before: number | null, after: number | null, includeUndated: boolean): boolean {
  if (before === null && after === null) return true;
  if (!y) return includeUndated;
  if (before !== null) {
    const earliest = y.min ?? (y.max !== null && y.max < before ? y.max : null);
    if (earliest === null || earliest >= before) return false;
  }
  if (after !== null) {
    const latest = y.max ?? (y.min !== null && y.min > after ? y.min : null);
    if (latest === null || latest <= after) return false;
  }
  return true;
}
