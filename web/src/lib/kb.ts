/** Knowledge base client: types, calls and display helpers. The workshop relays what the
 * project's KB program returns; nothing here interprets it. */
import { ApiError } from './api';

export type KbStatus = 'certified' | 'candidate' | 'blind' | 'rejected' | 'exploratory';
export interface KbItem {
  id: number; cite: string; path: string; loc: 'line' | 'page'; start: number; end: number;
  type: string; status: KbStatus | null; status_src: string | null; label: string | null; round: string | null;
  pages: string[]; date: string | null; year: string | null; title: string; heading: string | null;
  excerpt: string | null; snippet?: string; key: string | null; restricted?: number;
  /** For a round's result: the citation of its preregistration. */
  plan?: string;
}
export interface KbGroups { measured: KbItem[]; proposals: KbItem[]; owner: KbItem[]; symbols: KbItem[] }
export interface KbKnown {
  kind: string; value: string; query: string; counts: Record<keyof KbGroups, number>; groups: KbGroups;
  nothing_found: boolean; legend: Record<string, string>;
}
export interface KbGeneration { available: boolean; reason: string; model?: string }
export interface KbSummary { text: string; sentences: string[]; dropped_uncited: string[]; citations: Record<string, string>; label: string; model: string }
export interface KbIdea {
  idea: string; tested: KbItem[]; contenders: KbItem[]; constraints: KbItem[]; prior_research: KbItem[];
  owner_ideas: KbItem[]; fair_test: { rules: { cite: string; text: string }[]; registry_controls: KbItem[] };
  nothing_found: boolean; generation: KbGeneration; summary: KbSummary | null; notes: string[];
  /** Top passages that did not pass the relevance check (shown collapsed, labelled). */
  weak_matches?: KbItem[];
  /** Plain phrases in the idea that were also searched under the project's own words. */
  bridged?: { phrase: string; terms: string[]; source: string }[];
}
export interface KbStatusInfo {
  chunks: number; files: number; by_type: Record<string, number>; built: string | null; model: string | null;
  errors: number; generation: KbGeneration; source_base: string | null;
}

async function call<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try { const j = await res.json(); msg = j.error ?? msg; } catch { /* not JSON */ }
    throw new ApiError(res.status, 'kb', msg);
  }
  return res.json() as Promise<T>;
}

export const kbApi = {
  status: () => call<KbStatusInfo>('/api/kb/status'),
  known: (kind: 'page' | 'symbol' | 'finding' | 'test', value: string) =>
    call<KbKnown>(`/api/kb/known?${new URLSearchParams({ kind, value })}`),
  idea: (text: string, summarise = true) =>
    call<KbIdea>('/api/kb/idea', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text, summarise }) }),
  search: (q: string, k = 10) => call<{ hits: KbItem[] }>(`/api/kb/search?${new URLSearchParams({ q, k: String(k) })}`),
};

export const STATUS_TEXT: Record<KbStatus, string> = {
  certified: 'certified', candidate: 'candidate', blind: 'blind', rejected: 'rejected', exploratory: 'exploratory',
};
export const STATUS_HELP: Record<KbStatus, string> = {
  certified: 'An established constraint of this project (robust, or in the certified list).',
  candidate: 'Showed up beyond its null, but not certified.',
  blind: 'The method could not detect what it looked for (its positive control failed): no verdict either way.',
  rejected: 'Tested and not supported, only as narrowly as the test was worded.',
  exploratory: 'Untested, data only, or exploratory strength.',
};
export const TYPE_TEXT: Record<string, string> = {
  report: 'report', prereg: 'plan (prereg)', review: 'review', finding: 'finding', contender: 'hypothesis',
  'prior-research': 'prior research', source: 'source', history: 'history', 'owner-idea': 'owner idea',
  symbol: 'symbol data', overview: 'overview',
};

/** A link for a citation when the file is a tracked repo file and a base URL is known; else null. */
export function citeHref(it: Pick<KbItem, 'path' | 'loc' | 'start' | 'end' | 'restricted' | 'type'>, base: string | null): string | null {
  if (!base || it.restricted || it.type === 'source' || it.loc !== 'line') return null;
  const lines = it.end > it.start ? `#L${it.start}-L${it.end}` : `#L${it.start}`;
  return base + it.path.split('/').map(encodeURIComponent).join('/') + lines;
}

/** Whether an item is an interpretation or proposal (hidden while Fresh eyes is on). */
export function isInterpretation(it: Pick<KbItem, 'type' | 'label'>): boolean {
  return ['prior-research', 'source', 'history', 'owner-idea'].includes(it.type) || /proposal|owner/i.test(it.label ?? '');
}

/** Finding tags that mark prior proposals or interpretations on page views. */
export const INTERPRETATION_TAGS = ['prior-research', 'idea', 'owner-observation', 'later-writing'];
