import type { Finding, FindingStatus } from './api';

export const STATUS_LABEL: Record<FindingStatus, string> = {
  supported: 'supported', not_supported: 'not supported', open_lead: 'open lead', mixed: 'mixed', info: 'info',
};

/** Findings grouped by tag (a finding with several tags appears in each), untagged last; groups sorted by name. */
export function groupByTag(fs: Finding[]): [string, Finding[]][] {
  const groups = new Map<string, Finding[]>();
  for (const f of fs) {
    const tags = f.data.tags.length ? f.data.tags : ['(untagged)'];
    for (const t of tags) groups.set(t, [...(groups.get(t) ?? []), f]);
  }
  return [...groups.entries()].sort(([a], [b]) => (a === '(untagged)' ? 1 : b === '(untagged)' ? -1 : a.localeCompare(b)));
}

/** Every word of `q` appears in the finding's title, body, tags, page or key (case-insensitive). */
export function matches(f: Finding, q: string): boolean {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = [f.key, f.page ?? '', f.data.title, f.data.body, f.data.tags.join(' '), f.data.round ?? ''].join(' ').toLowerCase();
  return words.every((w) => hay.includes(w));
}

export type TextMode = 'off' | 'overlay' | 'side';
