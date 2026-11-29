/** Open a concept card from anywhere: `explain('ligature')`. ConceptLayer listens. */
export const EXPLAIN_EVENT = 'ws-explain';
export function explain(key: string) {
  window.dispatchEvent(new CustomEvent(EXPLAIN_EVENT, { detail: key }));
}

export const KIND_LABEL = { spot: 'Spot it', count: 'Count it', compare: 'Compare it', build: 'Build it', trace: 'Trace it', check: 'Check the reading', pick: 'Which symbol is this?' } as const;
export const KIND_ICON = { spot: '◎', count: '#', compare: '⇄', build: '✚', trace: '✎', check: '✔', pick: '⌗' } as const;

export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, (now - ms) / 1000);
  if (s < 90) return 'just now';
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  const d = Math.round(s / 86400);
  return d === 1 ? 'yesterday' : `${d} days ago`;
}

/** Only http(s) links from record data become hrefs (never javascript:, data: and the like). */
export function isUrl(s: string | null | undefined): s is string {
  return typeof s === 'string' && /^https?:\/\/[^\s]+$/i.test(s);
}
