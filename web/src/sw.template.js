/* Workshop service worker. vite.config.ts fills in the version and the precache list below.
 *  - app shell and hashed assets: precached, cache-first
 *  - other static files (icons, manifest, svg): stale-while-revalidate
 *  - /api/ GETs: network-first, cached copy only when offline; never non-GET, never event streams
 *  - the library lists (manuscripts, and the pages of each) are fetched into the API cache when the
 *    worker starts and when the page asks (WARM_LISTS), so the library opens offline after one visit
 *  - /tiles/ (content-addressed page tiles): cache-first in a bucket kept across builds, so a page
 *    seen once opens again with no network at all; capped at TILE_LIMIT entries, oldest dropped
 */
const VERSION = '__VERSION__';
const SHELL = `ws-shell-${VERSION}`;
const RUNTIME = `ws-runtime-${VERSION}`;
const API = `ws-api-${VERSION}`;
const PRECACHE = __PRECACHE__;
// Tiles never change at a given URL (the URL carries the image version), so this bucket is not tied to the app version.
const TILES = 'ws-tiles-v1';
const TILE_LIMIT = 4000;

self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(SHELL).then((c) => c.addAll(PRECACHE.map((u) => new Request(u, { cache: 'reload' })))));
});

self.addEventListener('activate', (e) => {
  e.waitUntil((async () => {
    const keep = new Set([SHELL, RUNTIME, API, TILES]);
    for (const k of await caches.keys()) if (k.startsWith('ws-') && !keep.has(k)) await caches.delete(k);
    await self.clients.claim();
    await warmLists();
  })());
});

// The library lists, so a first visit is enough to browse the library offline.
async function warmLists() {
  try {
    const cache = await caches.open(API);
    const res = await fetch('/api/manuscripts', { credentials: 'same-origin' });
    if (!res.ok) return;
    await cache.put('/api/manuscripts', res.clone());
    const list = await res.json();
    for (const m of Array.isArray(list) ? list.slice(0, 50) : []) {
      const url = `/api/manuscripts/${encodeURIComponent(m.slug)}/pages`;
      const r = await fetch(url, { credentials: 'same-origin' }).catch(() => null);
      if (r && r.ok) await cache.put(url, r);
    }
  } catch { /* offline or signed out: try again next time */ }
}

// The page asks for the new worker to take over when the person taps "Reload".
self.addEventListener('message', (e) => {
  if (e.data === 'SKIP_WAITING') self.skipWaiting();
  else if (e.data === 'WARM_LISTS') e.waitUntil(warmLists());
});

const isStream = (req, url) => /\/(stream|events)\/?$/.test(url.pathname) || (req.headers.get('accept') || '').includes('text/event-stream');

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET') return;                       // writes always go straight to the network
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname === '/sw.js') return;
  if (/\/font(\/|$)/.test(url.pathname)) return;      // manuscript fonts: addressed by hash, kept by the browser's own cache, never replayed from an old copy
  if (/\/(symbols|font-candidates)(\/|$)/.test(url.pathname)) return;  // large blobs (9-30 MB): bypass SW cache
  if (url.pathname.startsWith('/api/')) {
    if (isStream(req, url)) return;                       // SSE: never intercepted
    e.respondWith(networkFirst(req, API));
    return;
  }
  if (url.pathname.startsWith('/tiles/')) { e.respondWith(tileFirst(req)); return; }
  if (url.pathname.startsWith('/iiif/') || url.pathname.startsWith('/iiif-layers/')) return;          // page tiles are large: leave to the HTTP cache
  if (req.mode === 'navigate') { e.respondWith(shell(req)); return; }
  if (url.pathname.startsWith('/assets/')) { e.respondWith(cacheFirst(req)); return; }
  e.respondWith(staleWhileRevalidate(req));
});

async function shell(req) {
  try {
    const res = await fetch(req);
    if (res.ok) (await caches.open(SHELL)).put('/', res.clone());
    return res;
  } catch {
    return (await caches.match('/')) || Response.error();
  }
}

async function cacheFirst(req) {
  const hit = await caches.match(req);
  if (hit) return hit;
  const res = await fetch(req);
  if (res.ok) (await caches.open(SHELL)).put(req, res.clone());
  return res;
}

async function staleWhileRevalidate(req) {
  const cache = await caches.open(RUNTIME);
  const hit = await cache.match(req);
  const fresh = fetch(req).then((res) => { if (res.ok) cache.put(req, res.clone()); return res; });
  if (hit) { fresh.catch(() => {}); return hit; }
  return fresh;
}

async function networkFirst(req, name) {
  const cache = await caches.open(name);
  try {
    const res = await fetch(req);
    if (res.ok && res.status === 200) cache.put(req, res.clone());
    return res;
  } catch (err) {
    const hit = await cache.match(req);
    if (hit) return hit;
    throw err;
  }
}

let tileWrites = 0;
async function tileFirst(req) {
  const cache = await caches.open(TILES);
  const hit = await cache.match(req);
  if (hit) return hit;
  const res = await fetch(req);
  if (res.ok && res.status === 200) {
    await cache.put(req, res.clone());
    if (++tileWrites % 200 === 0) trimTiles(cache).catch(() => {});
  }
  return res;
}

// Cache Storage keeps insertion order for keys(), so the first entries are the oldest.
async function trimTiles(cache) {
  const keys = await cache.keys();
  for (let i = 0; i < keys.length - TILE_LIMIT; i++) await cache.delete(keys[i]);
}
