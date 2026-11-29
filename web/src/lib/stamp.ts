import type { Kind, Template } from './api';

/**
 * A note being placed: copied (placed once with the editor open), stamped on every tap (`keep`),
 * a palette tag placed without the editor (`instant`), or a template that asks for details.
 */
export interface Stamp {
  kind: Kind; body: string; tags: string[]; keep: boolean; placed: number;
  instant?: boolean; template?: Template | null;
}

export const MAX_RECENT = 8;

/** `body` first, then the earlier ones without it; blank text is ignored; at most `max`. */
export function pushRecent(list: string[], body: string, max = MAX_RECENT): string[] {
  const t = body.trim();
  if (!t) return list.slice(0, max);
  return [t, ...list.filter((x) => x !== t)].slice(0, max);
}

const key = (m: string) => `ws-recent-notes:${m}`;

export function loadRecent(m: string): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(key(m)) ?? '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string').slice(0, MAX_RECENT) : [];
  } catch { return []; }
}

export function saveRecent(m: string, list: string[]) {
  try { localStorage.setItem(key(m), JSON.stringify(list.slice(0, MAX_RECENT))); } catch { /* private mode */ }
}

/** The stamp survives page changes (and reloads in the same tab). */
export function loadStamp(): Stamp | null {
  try {
    const v = JSON.parse(sessionStorage.getItem('ws-stamp') ?? 'null');
    return v && typeof v.body === 'string' ? v : null;
  } catch { return null; }
}

export function saveStamp(s: Stamp | null) {
  try { s ? sessionStorage.setItem('ws-stamp', JSON.stringify(s)) : sessionStorage.removeItem('ws-stamp'); } catch { /* private mode */ }
}

/** Short form of a note's text for the banner. */
export const preview = (body: string, n = 40) => (body.length > n ? `${body.slice(0, n - 1)}…` : body);
