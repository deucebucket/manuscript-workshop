// Live updates from the server (SSE): notes, counts, records, "look here" requests, and the library
// itself (manuscripts added or removed, imports in progress). Library changes refresh the lists.
import type { Region, WsEvent } from '../api';
import { newSlugs } from '../importer';
import { applyImportEvent, importState } from '../importjobs.svelte';
import { openStream } from '../stream';
import { api } from '../api';
import type { Nav } from './nav.svelte';
import type { PageState } from './page.svelte';
import type { Shelf } from './shelf.svelte';

export const LIVE_KINDS = [
  'annotation.created', 'annotation.updated', 'counts.updated', 'record.updated', 'focus',
  'manuscript.added', 'manuscript.removed', 'manuscript.updated',
  'import.requested', 'import.progress', 'import.done', 'import.failed', 'import.removed',
];

/** Library-changing events arrive in bursts during an import: refresh at most every `ms`. */
export function throttled(fn: () => void, ms = 1500) {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let again = false;
  return () => {
    if (timer) { again = true; return; }
    fn();
    timer = setTimeout(() => { timer = null; if (again) { again = false; fn(); } }, ms);
  };
}

export function startLive(d: { nav: Nav; page: PageState; shelf: Shelf; onFocus: (f: { region: Region | null; nonce: number }) => void; onStatus: (c: boolean) => void }) {
  const { nav, page, shelf } = d;
  const refreshLibrary = throttled(() => nav.loadManuscripts());
  const refreshPages = throttled(() => { if (nav.route.m) nav.loadPages(nav.route.m, true); });

  function onEvent(e: WsEvent) {
    const m = nav.route.m;
    if (e.kind.startsWith('manuscript.')) {
      refreshLibrary();
      if (e.payload?.slug === m || e.payload?.manuscript === m) {
        if (e.kind === 'manuscript.removed') nav.go({ m: null, p: null }); else refreshPages();
      }
      return;
    }
    if (e.kind.startsWith('import.')) {
      applyImportEvent(e);
      const fresh = newSlugs(importState.jobs, nav.manuscripts.map((x) => x.slug));
      if (fresh.length || e.kind === 'import.removed' || e.kind === 'import.done') refreshLibrary();
      if ((e.kind === 'import.progress' || e.kind === 'import.done') && m && e.payload?.slug === m) refreshPages();
      return;
    }
    if (e.kind === 'focus') {
      if (Date.now() - e.ts_ms > 60_000) return; // a replayed, stale request
      const f = e.payload as { manuscript: string; page: string; region: Region | null };
      if (f.manuscript !== m || f.page !== nav.route.p) nav.go({ m: f.manuscript, p: f.page });
      d.onFocus({ region: f.region ?? null, nonce: e.seq });
    } else if (e.kind === 'counts.updated') {
      if (e.payload?.manuscript === m) page.refreshCounts();
    } else if (e.kind === 'record.updated') {
      if (e.payload?.manuscript !== m) return;
      if (e.payload?.collection === 'item' || e.payload?.collection === 'item_link') { shelf.refresh(m); return; }
      if (!e.payload?.page || e.payload.page === nav.route.p) page.refreshResearch();
      if (nav.route.view === 'research' && m) page.refreshAllFindings(m);
    } else if (e.payload?.manuscript === m && e.payload?.page === nav.route.p) {
      page.refreshAnnotations();
    }
  }

  return openStream({ kinds: LIVE_KINDS, onEvent, catchUp: api.eventsSince, onStatus: d.onStatus });
}
