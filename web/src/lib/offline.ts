// What the page area shows while a page loads, fails or waits for the network.
// The rule: the image on screen always belongs to the page in the title. A failed load clears it
// and shows a card; going back online retries the page that failed.

export type Load =
  | { s: 'idle' }
  | { s: 'loading'; key: string }
  | { s: 'ready'; key: string }
  | { s: 'offline'; key: string }
  | { s: 'error'; key: string; message: string };

export type LoadEvent =
  | { e: 'request'; key: string }
  | { e: 'loaded'; key: string }
  | { e: 'failed'; key: string; offline: boolean; message: string }
  | { e: 'online' }
  | { e: 'clear' };

export function reduce(st: Load, ev: LoadEvent): Load {
  switch (ev.e) {
    case 'request': return { s: 'loading', key: ev.key };
    case 'clear': return { s: 'idle' };
    case 'loaded':
      // A late answer for a page the reader has already left changes nothing.
      return 'key' in st && st.key === ev.key ? { s: 'ready', key: ev.key } : st;
    case 'failed':
      if (!('key' in st) || st.key !== ev.key) return st;
      return ev.offline ? { s: 'offline', key: ev.key } : { s: 'error', key: ev.key, message: ev.message };
    case 'online':
      return st.s === 'offline' ? { s: 'loading', key: st.key } : st;
  }
}

/** The loaded page may be drawn only when it is the page the state is about and it is ready. */
export const showable = (st: Load, key: string | null): boolean => st.s === 'ready' && st.key === key;

/** A fetch that never reached the server: offline, DNS, refused, or the service worker had no copy. */
export function isNetworkFailure(err: unknown, online: boolean): boolean {
  if (!online) return true;
  if (err instanceof TypeError) return true;
  const status = (err as { status?: number } | null)?.status;
  return status === 502 || status === 503 || status === 504;
}
