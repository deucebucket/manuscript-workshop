<script lang="ts">
  import { onMount } from 'svelte';
  import { api, ApiError, type Annotation, type CountInput, type CountsExport, type Finding, type Kind, type Manuscript, type Page, type PageCounts, type PageDetail, type PageTest, type Region, type TextLayer, type WsEvent } from './lib/api';
  import type { TextMode } from './lib/research';
  import { loadRecent, loadStamp, preview, pushRecent, saveRecent, saveStamp, type Stamp } from './lib/stamp';
  import { addPreset } from './lib/palette';
  import type { NoteFields, Palette, Template } from './lib/api';
  import TagPalette from './components/TagPalette.svelte';
  import SymbolLab from './components/SymbolLab.svelte';
  import PwaBar from './components/PwaBar.svelte';
  import Explore from './lib/explore/Explore.svelte';
  import ConceptLayer from './lib/explore/ConceptLayer.svelte';
  import type { Pt } from './lib/coords';
  import { formatHash, parseHash, pickManuscript, readLastManuscript, rememberManuscript, type Route } from './lib/route';
  import { openStream } from './lib/stream';
  import ChatPanel from './components/ChatPanel.svelte';
  import PagePanel from './components/PagePanel.svelte';
  import ResearchView from './components/ResearchView.svelte';
  import TestsView from './components/TestsView.svelte';
  import TextPane from './components/TextPane.svelte';
  import ViewTools from './components/ViewTools.svelte';
  import { parseCmap, codePoints } from './lib/coverage';
  import { loadLastFilter, saveLastFilter } from './lib/layers';
  import { captionFor, fontOptions, loadChoice, pickVariant, saveChoice, variantLabel, type FontVariant } from './lib/fontchoice';
  import { isAlphabetLayer, sortAlphabets } from './lib/alphabet';
  import type { OverlayInfo } from './components/OverlayLayers.svelte';
  import { correctionNote, loadPref, savePref, type Correction, type OverlayMeta, type OverlayPref } from './lib/overlay';
  import LibraryNav from './components/LibraryNav.svelte';
  import CountsSheet from './components/CountsSheet.svelte';
  import { nextUncounted, isCounted } from './lib/counts';
  import NoteSheet from './components/NoteSheet.svelte';
  import PageViewer from './components/PageViewer.svelte';
  import { kb, startKb } from './lib/kb.svelte';
  import { INTERPRETATION_TAGS } from './lib/kb';
  import FiltersView from './components/FiltersView.svelte';
  import ItemsDrawer from './components/ItemsDrawer.svelte';
  import CompareView from './components/CompareView.svelte';
  import {
    decodeCompareTarget, encodeCompareTarget, newLinkKey,
    type CompareTarget, type CropBox, type ItemLinkRec, type LinkEndpointKind, type SavedItem, type SavedItemRec,
  } from './lib/items';

  let route = $state<Route>(parseHash(location.hash));
  let manuscripts = $state<Manuscript[]>([]);
  let pages = $state<Page[]>([]);
  let detail = $state<PageDetail | null>(null);
  let annotations = $state<Annotation[]>([]);
  let loadError = $state<string | null>(null);
  let sheetError = $state<string | null>(null);

  let counts = $state<PageCounts | null>(null);
  let countsExport = $state<CountsExport | null>(null);
  let countsOpen = $state(false);
  let countsError = $state<string | null>(null);
  const countedPages = $derived(countsExport?.pages.filter(isCounted).length ?? 0);

  let navOpen = $state(false);   // phone: the library drawer
  let navHidden = $state(false); // computer: library column hidden by hand
  let navForced = $state(false); // computer: library kept even while side panels are open
  function toggleNav() {
    if (!matchMedia('(min-width: 900px)').matches) { navOpen = true; return; }
    const nav = document.querySelector('.nav');
    const shown = !!nav && getComputedStyle(nav).display !== 'none';
    if (shown) { navHidden = true; navForced = false; } else { navHidden = false; navForced = true; }
  }
  let assistantOpen = $state(false); // the docked assistant chat

  // Research: findings and tests of this page, all findings of the manuscript.
  let pageFindings = $state<Finding[]>([]);
  let pageTests = $state<PageTest[]>([]);
  let allFindings = $state<Finding[]>([]);
  let allLoading = $state(false);
  let researchOpen = $state(false);
  let researchTab = $state<'findings' | 'tests'>('findings');

  // Text layers, font and image tools.
  const pref = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
  const setPref = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };
  let textLayers = $state<TextLayer[]>([]);
  let layerId = $state(pref('ws-text-layer', ''));
  let textMode = $state<TextMode>(pref('ws-text-mode', 'off') as TextMode);
  let opacity = $state(0.75);
  let contrast = $state(1);
  let mirror = $state(false);
  let toolsOpen = $state(false);
  // Overlay layers of the page (per-page vector drawings); switches are kept per layer in localStorage.
  let overlayMetas = $state<OverlayMeta[]>([]);
  let overlayPrefs = $state<Record<string, OverlayPref>>({});
  let overlayInfo = $state<Record<string, OverlayInfo>>({});
  function setOverlayPref(layer: string, p: OverlayPref) { overlayPrefs[layer] = p; savePref(layer, p); }
  /** The corrections path: a tapped overlay item marked wrong becomes an ordinary note at the tap point. */
  async function markOverlayWrong(a: Correction) {
    if (!detail) return;
    const made = await api.create(detail.manuscript, detail.page, correctionNote(a, detail.image.sha256));
    annotations = [...annotations.filter((x) => x.id !== made.id), made];
  }
  // Reading connections layer: persistent cropped items, personal shelf drawer, and bidirectional links.
  let savedItems = $state<SavedItemRec[]>([]);
  let itemLinks = $state<ItemLinkRec[]>([]);
  let itemsOpen = $state(false);
  let itemCropping = $state(false);
  let selectedItemKey = $state<string | null>(null);
  let itemsLoadedFor: string | null = null;
  async function refreshItems(m = route.m) {
    if (!m) return;
    const [its, lks] = await Promise.all([
      api.items(m).catch(() => [] as SavedItemRec[]),
      api.links(m).catch(() => [] as ItemLinkRec[]),
    ]);
    if (route.m === m) { savedItems = its; itemLinks = lks; }
  }
  $effect(() => {
    const m = route.m;
    if (!m || m === itemsLoadedFor) return;
    itemsLoadedFor = m;
    refreshItems(m);
  });
  const pageItems = $derived(savedItems.filter((x) => x.data.page === route.p));

  async function saveNewItem(key: string, data: SavedItem, linkTo?: { kind: LinkEndpointKind; key: string; label: string } | null) {
    if (!route.m) return;
    const saved = await api.putItem(route.m, key, data);
    savedItems = [saved, ...savedItems.filter((x) => x.key !== saved.key)];
    if (linkTo) {
      await createItemLink('item', saved.key, linkTo.kind, linkTo.key, linkTo.label);
    }
  }
  async function updateSavedItem(key: string, data: SavedItem) {
    if (!route.m) return;
    const saved = await api.putItem(route.m, key, data);
    savedItems = savedItems.map((x) => (x.key === key ? saved : x));
  }
  async function deleteSavedItem(key: string) {
    if (!route.m) return;
    await api.deleteItem(route.m, key);
    savedItems = savedItems.filter((x) => x.key !== key);
    itemLinks = itemLinks.filter((l) => !((l.data.from_kind === 'item' && l.data.from_key === key) || (l.data.to_kind === 'item' && l.data.to_key === key)));
    if (selectedItemKey === key) selectedItemKey = null;
  }
  async function createItemLink(fromKind: LinkEndpointKind, fromKey: string, toKind: LinkEndpointKind, toKey: string, label: string) {
    if (!route.m) return;
    const lkKey = newLinkKey(fromKind, fromKey, toKind, toKey, itemLinks.map((x) => x.key));
    const saved = await api.putLink(route.m, lkKey, { from_kind: fromKind, from_key: fromKey, to_kind: toKind, to_key: toKey, label, notes: '' });
    itemLinks = [saved, ...itemLinks.filter((x) => x.key !== saved.key)];
  }
  async function deleteItemLink(linkKey: string) {
    if (!route.m) return;
    await api.deleteLink(route.m, linkKey);
    itemLinks = itemLinks.filter((x) => x.key !== linkKey);
  }
  function goToItemPage(page: string, box?: CropBox | null) {
    if (!route.m) return;
    go({ m: route.m, p: page });
    if (box) {
      focus = { region: { image: '', shape: { type: 'rect', x: box.x, y: box.y, w: Math.max(1e-4, box.w), h: Math.max(1e-4, box.h) } }, nonce: Date.now() };
    }
  }
  function openCompare(a: CompareTarget, b: CompareTarget) {
    if (!route.m) return;
    itemsOpen = false;
    selectedItemKey = null;
    go({ m: route.m, view: 'compare', a: encodeCompareTarget(a), b: encodeCompareTarget(b) });
  }
  const compareTargetA = $derived<CompareTarget>(
    decodeCompareTarget(route.a) ?? (savedItems[0] ? { kind: 'item', key: savedItems[0].key } : { kind: 'page', page: route.p ?? pages[0]?.page ?? 'f1r' }),
  );
  const compareTargetB = $derived<CompareTarget>(
    decodeCompareTarget(route.b) ?? (savedItems[1] ? { kind: 'item', key: savedItems[1].key } : { kind: 'page', page: pages.find((p) => p.page !== (compareTargetA.kind === 'page' ? compareTargetA.page : savedItems.find((i) => i.key === compareTargetA.key)?.data.page))?.page ?? pages[0]?.page ?? 'f1r' }),
  );

  let cropping = $state(false);   // dragging a box on the page for the Symbol Lab
  let highlight = $state<string | null>(null);
  let fontFamily = $state<string | null>(null);
  // Researcher alphabets (alpha_* layers) have their own picker; the Layer picker lists the rest.
  let alphabet = $state(pref('ws-alphabet', ''));
  const baseLayers = $derived(textLayers.filter((l) => !isAlphabetLayer(l)));
  const alphaLayers = $derived(sortAlphabets(textLayers.filter(isAlphabetLayer)));
  const alphaLayer = $derived(alphabet ? alphaLayers.find((l) => l.layer === alphabet) ?? null : null);
  const textLayer = $derived(alphaLayer ?? baseLayers.find((l) => l.layer === layerId) ?? baseLayers[0] ?? null);
  // Which pages have line positions, per layer (for the Aa menu).
  let textSummary = $state<{ page: string; layer: string; lines: number; boxed: number }[]>([]);
  let summaryFor: string | null = null;
  $effect(() => {
    const m = route.m;
    if (!m || m === summaryFor) return;
    summaryFor = m;
    api.textSummary(m).then((x) => { if (route.m === m) textSummary = x; }, () => {});
  });
  const overlayPages = $derived.by(() => {
    const layer = textLayer?.layer;
    const boxed = new Set(textSummary.filter((x) => x.layer === layer && x.boxed > 0).map((x) => x.page));
    return pages.filter((pg) => boxed.has(pg.page));
  });
  $effect(() => { setPref('ws-text-layer', layerId); setPref('ws-text-mode', textMode); setPref('ws-alphabet', alphabet); });
  // A layer without positions cannot be an overlay: show it side by side instead (the choice is kept).
  const layerHasBoxes = $derived(!!textLayer?.lines.some((l) => l.box));
  const shownMode = $derived<TextMode>(textMode === 'overlay' && textLayer && !layerHasBoxes ? 'side' : textMode);
  // The chat needs an [assistant] table in the server config; without it the routes are 404.
  let assistantAvailable = $state(false);
  let selectedId = $state<number | null>(null);
  let popupId = $state<number | null>(null); // note shown in the bubble on the image
  let placing = $state(false); // "+" pressed: the next tap on the page pins a note
  // A copied note: the next tap places it (editor opens prefilled), or with `keep` every tap drops it.
  let stamp = $state<Stamp | null>(loadStamp());
  let prefill = $state<{ kind: Kind; body: string; tags: string[]; template?: Template | null } | null>(null);
  // Tag palette of the manuscript (manuscript data, editable here and by agents).
  let palette = $state<Palette | null>(null);
  let paletteOpen = $state(false);
  let paletteKeep = $state(false);
  let paletteFor: string | null = null;
  $effect(() => {
    const m = route.m;
    if (!m || m === paletteFor) return;
    paletteFor = m;
    api.presets(m).then((p) => { if (route.m === m) palette = p; }, () => (palette = { groups: [], templates: [] }));
  });
  let recent = $state<string[]>([]);
  $effect(() => { saveStamp(stamp); });
  $effect(() => { if (route.m) recent = loadRecent(route.m); });
  $effect(() => { if (route.m) rememberManuscript(route.m); });
  // A stamp in progress keeps placement armed (also after moving to another page).
  $effect(() => { if (stamp && route.view === 'page') placing = true; });
  let me = $state<string | null>(null);
  let draft = $state<Pt | null>(null); // a new point note being written
  let focus = $state<{ region: Region | null; nonce: number } | null>(null);
  let connected = $state(true);
  let viewer: PageViewer | undefined = $state();

  const sheetMode = $derived(draft ? 'new' : selectedId !== null ? 'view' : null);
  const sheetOpen = $derived((route.view === 'page' && (sheetMode !== null || (countsOpen && counts !== null) || researchOpen || itemsOpen)) || (route.view === 'compare' && itemsOpen));
  // Over the image, lines without a position are listed beside it (side panel only).
  const unboxedOnly = $derived(shownMode === 'overlay' && !!textLayer?.lines.some((l) => !l.box));
  const sideBySide = $derived(route.view === 'page' && (shownMode === 'side' || unboxedOnly) && !!detail);
  const currentMs = $derived(manuscripts.find((x) => x.slug === route.m) ?? null);
  const root = $derived(annotations.find((a) => a.id === selectedId) ?? null);
  const replies = $derived(annotations.filter((a) => a.parent !== null && a.parent === selectedId));
  const markers = $derived(annotations.filter((a) => a.region && a.parent === null && a.status !== 'deleted'));
  const popup = $derived(markers.find((a) => a.id === popupId) ?? null);
  // Research findings pinned to a spot show as ★ markers too (negative ids: not annotations).
  // Fresh eyes: prior proposals and interpretations stay off the page view until asked for.
  const freshHidden = (f: Finding) => kb.freshEyes && f.data.tags.some((t) => INTERPRETATION_TAGS.includes(t));
  const findingMarkers = $derived(pageFindings.filter((f) => !freshHidden(f)).filter((f) => f.data.region).map((f, i): Annotation => ({
    id: -(i + 1), author: f.author, created_ms: f.ts_ms, updated_ms: f.ts_ms, status: null, manuscript: route.m ?? '',
    page: f.page ?? '', region: f.data.region, kind: 'finding', body: f.data.title, tags: f.data.tags, parent: null,
  })));
  const idx = $derived(pages.findIndex((p) => p.page === route.p));
  const label = $derived(route.view === 'research' ? 'Research findings' : route.view === 'tests' ? 'Tests' : route.view === 'lab' ? 'Symbol Lab' : route.view === 'explore' ? 'Explore' : route.view === 'compare' ? 'Side-by-Side' : route.view === 'filters' ? `${pages[idx]?.label ?? route.p ?? ''} · Filters` : pages[idx]?.label ?? route.p ?? '');
  const labComposition = $derived(route.view === 'lab' && route.m && route.t ? `${route.m}/${route.t}` : null);
  let labEquation = $state<string | null>(null);
  function cropDone(box: { x: number; y: number; w: number; h: number } | null) {
    cropping = false;
    if (!box || !route.m || !route.p) return;
    try { sessionStorage.setItem('ws-lab-crop', JSON.stringify({ m: route.m, page: route.p, ...box })); } catch { /* no storage */ }
    go({ m: route.m, view: 'lab', t: null });
  }

  const go = (r: Partial<Route> & { m: string | null }) => { location.hash = formatHash(r); };
  // Flipping layers rewrites the link in place (no history entry per flip) and the route follows it.
  /** Open the filters view of this page, on the filter used last. */
  function openFilters() {
    if (!route.m || !route.p) return;
    go({ m: route.m, p: route.p, view: 'filters', l: loadLastFilter(route.m), c: null });
  }
  function filtersRoute(l: string | null, c: string | null) {
    if (!route.m || !route.p) return;
    saveLastFilter(route.m, l);
    history.replaceState(null, '', formatHash({ m: route.m, p: route.p, view: 'filters', l, c }));
    route = parseHash(location.hash);
  }
  const errText = (e: unknown) => (e instanceof ApiError ? (e.code === 'stale_image' ? 'This page image changed since it was loaded. Reloading it; try again.' : e.message) : String(e));

  // Load pages when the manuscript changes, and pick page 1 if none is chosen.
  let loadedM: string | null = null;
  $effect(() => {
    const m = route.m;
    if (!m || m === loadedM) return;
    loadedM = m;
    api.pages(m).then((ps) => {
      if (loadedM !== m) return;
      pages = [...ps].sort((a, b) => a.order - b.order);
      loadError = null;
      if (!route.p && route.view === 'page' && pages[0]) go({ m, p: pages[0].page });
    }, (e) => { loadError = errText(e); });
  });

  let loadToken = 0;
  async function loadPage(m: string, p: string) {
    const t = ++loadToken;
    try {
      const [d, a] = await Promise.all([api.page(m, p), api.annotations(m, p)]);
      if (t !== loadToken) return;
      detail = d; annotations = a; loadError = null;
      refreshResearch();
    } catch (e) { if (t === loadToken) loadError = errText(e); }
  }
  async function refreshAnnotations() {
    if (!route.m || !route.p) return;
    const [m, p] = [route.m, route.p];
    const a = await api.annotations(m, p).catch(() => null);
    if (a && route.m === m && route.p === p) annotations = a;
  }

  $effect(() => {
    const { m, p } = route;
    selectedId = null; popupId = null; selectedItemKey = null; itemCropping = false; overlayMetas = []; overlayInfo = {}; placing = !!stamp; draft = null; sheetError = null; countsError = null;
    highlight = null;
    if (m && p && route.view === 'page') { loadPage(m, p); refreshCounts(); } else if (route.view === 'page') { detail = null; counts = null; }
  });

  async function refreshResearch() {
    const [m, p] = [route.m, route.p];
    if (!m || !p) return;
    const [f, t, x, ov] = await Promise.all([
      api.findings(m, { page: p }).catch(() => [] as Finding[]),
      api.pageTests(m, p).catch(() => [] as PageTest[]),
      api.pageText(m, p).catch(() => [] as TextLayer[]),
      api.pageOverlays(m, p).catch(() => [] as OverlayMeta[]),
    ]);
    if (route.m !== m || route.p !== p) return;
    pageFindings = f; pageTests = t; textLayers = x;
    for (const o of ov) if (!overlayPrefs[o.layer]) overlayPrefs[o.layer] = loadPref(o.layer);
    overlayMetas = ov;
  }
  async function refreshAllFindings() {
    const m = route.m;
    if (!m) return;
    allLoading = true;
    const f = await api.findings(m).catch(() => [] as Finding[]);
    if (route.m === m) { allFindings = f; allLoading = false; }
  }
  // The manuscript-wide findings back the research view and the dashboard counts.
  $effect(() => { if (route.m && (route.view === 'research' || route.view === 'tests')) refreshAllFindings(); });

  // The manuscript's fonts: the default (the current release) and any named variants (per-scribe, older rounds).
  // The choice is remembered per viewer. The font file is addressed by its hash, so a new font is never served from an old cache.
  let fontVariants = $state<FontVariant[]>([]);
  let fontChoice = $state<string>('default');
  let fontChoiceFor: string | null = null;
  const fontOpts = $derived(fontOptions(fontVariants));
  // An alphabet layer is drawn by the alphabet's own font (variant of the same name), not by a scribe font.
  const activeFont = $derived(alphaLayer ? fontVariants.find((v) => v.variant === alphaLayer.layer) ?? null : pickVariant(fontVariants, fontChoice));
  const fontLabel = $derived(activeFont ? variantLabel(activeFont) : null);
  $effect(() => {
    const m = route.m;
    if (!m || m === fontChoiceFor) return;
    fontChoiceFor = m; fontVariants = []; fontFamily = null;
    fontChoice = loadChoice(m) ?? 'default';
    api.fontVariants(m).then((vs) => { if (fontChoiceFor === m) fontVariants = vs; }).catch(() => {});
  });
  $effect(() => {   // remember a deliberate choice
    const m = route.m, c = fontChoice;
    if (m && m === fontChoiceFor && fontVariants.length) saveChoice(m, c);
  });
  // Each font is fetched once, read for the characters it really has (so a missing one is shown as "?" and never
  // silently drawn in some other font), and added under a name that carries its hash.
  const loadedFaces = new Map<string, Set<number> | null>();
  let fontCov = $state<Set<number> | null>(null);
  const fontBorrowed = $derived(codePoints(activeFont?.borrowed));
  $effect(() => {
    const m = route.m, v = activeFont;
    if (!m || !v) { fontFamily = null; fontCov = null; return; }
    const family = `ws-font-${m.replace(/[^A-Za-z0-9_-]/g, '_')}-${v.variant.replace(/[^A-Za-z0-9_-]/g, '_')}-${v.sha256.slice(0, 8)}`;
    if (loadedFaces.has(family)) { fontFamily = family; fontCov = loadedFaces.get(family) ?? null; return; }
    (async () => {
      const buf = await (await fetch(api.fontUrl(m, v.variant, v.sha256))).arrayBuffer();
      const cov = parseCmap(buf);
      const face = new FontFace(family, buf);
      await face.load();
      (document.fonts as any).add(face);
      loadedFaces.set(family, cov);
      if (route.m === m && activeFont?.sha256 === v.sha256 && activeFont.variant === v.variant) { fontFamily = family; fontCov = cov; }
    })().catch(() => {});
  });

  function pickLine(n: string) {
    highlight = n;
    const box = textLayer?.lines.find((l) => l.n === n)?.box;
    if (box) viewer?.flyToBox(box);
  }

  async function refreshCounts() {
    const [m, p] = [route.m, route.p];
    if (!m || !p) return;
    const [c, x] = await Promise.all([api.counts(m, p).catch(() => null), api.countsExport(m).catch(() => null)]);
    if (route.m !== m) return;
    if (x) countsExport = x;
    if (c && route.p === p) counts = c;
  }
  async function saveCount(field: string, input: CountInput) {
    if (!route.m || !route.p) return;
    countsError = null;
    try {
      const c = await api.setCounts(route.m, route.p, { [field]: input });
      counts = c;
      api.countsExport(route.m).then((x) => (countsExport = x), () => {});
    } catch (e) { countsError = errText(e); throw e; }
  }
  function nextCounted() {
    if (!countsExport || !route.m) return;
    const n = nextUncounted(countsExport, route.p);
    if (n) go({ m: route.m, p: n });
  }

  function onEvent(e: WsEvent) {
    if (e.kind === 'focus') {
      if (Date.now() - e.ts_ms > 60_000) return; // a replayed, stale request
      const f = e.payload as { manuscript: string; page: string; region: Region | null };
      if (f.manuscript !== route.m || f.page !== route.p) go({ m: f.manuscript, p: f.page });
      focus = { region: f.region ?? null, nonce: e.seq };
    } else if (e.kind === 'counts.updated') {
      if (e.payload?.manuscript === route.m) refreshCounts();
    } else if (e.kind === 'record.updated') {
      if (e.payload?.manuscript !== route.m) return;
      if (e.payload?.collection === 'item' || e.payload?.collection === 'item_link') {
        refreshItems(route.m);
        return;
      }
      if (!e.payload?.page || e.payload.page === route.p) refreshResearch();
      if (route.view === 'research') refreshAllFindings();
    } else if (e.payload?.manuscript === route.m && e.payload?.page === route.p) {
      refreshAnnotations();
    }
  }

  onMount(() => {
    startKb();
    api.assistantSources().then(() => (assistantAvailable = true), () => (assistantAvailable = false));
    api.me().then((x) => (me = x.author), () => {});
    // A bare route (#/lab, #/research: the install shortcuts) opens the manuscript used last, else the first.
    const fillManuscript = () => {
      if (route.m || route.view === 'chat' || !manuscripts.length) return;
      const m = pickManuscript(manuscripts.map((x) => x.slug), readLastManuscript());
      if (m) go({ m, p: null, view: route.view });
    };
    const onHash = () => { route = parseHash(location.hash); fillManuscript(); };
    addEventListener('hashchange', onHash);
    api.manuscripts().then((ms) => {
      manuscripts = ms;
      fillManuscript();
    }, (e) => { loadError = errText(e); });
    const s = openStream({
      kinds: ['annotation.created', 'annotation.updated', 'counts.updated', 'record.updated', 'focus'],
      onEvent, catchUp: api.eventsSince, onStatus: (c) => (connected = c),
    });
    return () => { removeEventListener('hashchange', onHash); s.close(); };
  });

  function startNew(pt: Pt | null) {
    if (!pt) return;
    selectedId = null; sheetError = null; countsOpen = false; researchOpen = false; draft = pt;
  }
  /** A marker tap shows the note in a bubble on the image; the side sheet is for replies and tags. */
  function select(id: number) {
    placing = false;
    if (id < 0) { popupId = null; closeSheet(); countsOpen = false; researchOpen = true; researchTab = 'findings'; return; }
    const a = annotations.find((x) => x.id === id);
    if (a?.region) { popupId = popupId === id ? null : id; return; }
    openThread(id);
  }
  function openThread(id: number) { popupId = null; countsOpen = false; researchOpen = false; draft = null; sheetError = null; selectedId = id; }
  async function editNote(id: number, body: string) {
    const upd = await api.update(id, { body });
    annotations = annotations.map((x) => (x.id === id ? upd : x));
  }
  async function deleteNote(id: number) {
    const upd = await api.update(id, { status: 'deleted' });
    annotations = annotations.map((x) => (x.id === id ? upd : x));
    popupId = null;
  }
  function place(pt: Pt) {
    if (stamp?.template) {            // a template asks its questions every time
      placing = !!stamp.keep;
      prefill = { kind: stamp.kind, body: stamp.body, tags: stamp.tags, template: stamp.template };
      startNew(pt);
      return;
    }
    if (stamp?.keep) { stampAt(pt); return; }
    if (stamp?.instant) { const s = stamp; stampAt(pt).then(() => { if (stamp === s || stamp?.body === s.body) endStamp(); }); return; }
    placing = false;
    prefill = stamp ? { kind: stamp.kind, body: stamp.body, tags: stamp.tags } : null;
    startNew(pt);
  }
  /** A palette chip was tapped: the next tap on the page places it. */
  function pickTag(tag: string, template: Template | null) {
    popupId = null; closeSheet();
    stamp = { kind: 'note', body: tag, tags: [], keep: paletteKeep, placed: 0, instant: !template, template };
    placing = true;
    if (matchMedia('(max-width: 899px)').matches) paletteOpen = false;   // phone: get the palette out of the way
  }
  /** A palette chip was dropped on the page. */
  function dropTag(tag: string, templateName: string | null, pt: Pt) {
    const t = templateName ? palette?.templates.find((x) => x.name === templateName) ?? null : null;
    if (t) { prefill = { kind: 'note', body: t.tag, tags: [], template: t }; startNew(pt); return; }
    const s: Stamp = { kind: 'note', body: tag, tags: [], keep: false, placed: 0, instant: true };
    placeNote(s, pt);
  }
  async function savePalette(p: Palette) {
    if (!route.m) return;
    palette = await api.putPresets(route.m, p);
  }
  async function presetFrom(a: Annotation) {
    if (!palette || !route.m) return;
    await savePalette(addPreset(palette, a.body)).catch((e) => (sheetError = errText(e)));
  }
  async function saveFields(id: number, fields: NoteFields) {
    const upd = await api.update(id, { fields });
    annotations = annotations.map((x) => (x.id === id ? upd : x));
  }
  function copyNote(a: Annotation) {
    stamp = { kind: a.kind, body: a.body, tags: [...a.tags], keep: false, placed: 0 };
    popupId = null; closeSheet(); placing = true;
  }
  function endStamp() { stamp = null; placing = false; prefill = null; }
  function remember(body: string) {
    if (!route.m) return;
    recent = pushRecent(recent, body);
    saveRecent(route.m, recent);
  }
  /** Drop a copy of the stamped note at `pt` without opening the editor. */
  async function stampAt(pt: Pt) {
    if (!stamp) return;
    await placeNote(stamp, pt);
  }
  async function placeNote(s: Stamp, pt: Pt) {
    if (!detail) return;
    await guarded(async () => {
      const made = await api.create(detail!.manuscript, detail!.page, {
        kind: s.kind, body: s.body, tags: s.tags, region: { image: detail!.image.sha256, shape: { type: 'point', x: pt.x, y: pt.y } },
      });
      annotations = [...annotations.filter((x) => x.id !== made.id), made];
      if (stamp && stamp.body === s.body) stamp = { ...stamp, placed: stamp.placed + 1 };
      remember(s.body);
      navigator.vibrate?.(10);
    }).catch(() => {});
  }

  function popOut() {
    const w = window.open(`${location.pathname}#/chat`, 'workshop-chat', 'popup,width=480,height=820');
    if (w) assistantOpen = false;
  }
  function closeSheet() { draft = null; selectedId = null; sheetError = null; }

  async function guarded(fn: () => Promise<void>) {
    sheetError = null;
    try { await fn(); } catch (e) {
      sheetError = errText(e);
      if (e instanceof ApiError && e.code === 'stale_image' && route.m && route.p) loadPage(route.m, route.p);
      throw e;
    }
  }

  async function create(a: { kind: Kind; body: string; tags: string[]; keep: boolean; fields: NoteFields | null }) {
    if (!detail || !draft) return;
    const pt = draft;
    const { keep, fields, ...note } = a;
    const fromTemplate = prefill?.template ?? null;
    await guarded(async () => {
      const made = await api.create(detail!.manuscript, detail!.page, {
        ...note, ...(fields ? { fields } : {}), region: { image: detail!.image.sha256, shape: { type: 'point', x: pt.x, y: pt.y } },
      });
      annotations = [...annotations.filter((x) => x.id !== made.id), made];
      remember(note.body);
      if (fromTemplate && stamp?.template && stamp.keep) {   // template stamping: ask again at the next tap
        draft = null; prefill = null; stamp = { ...stamp, placed: stamp.placed + 1 }; placing = true; return;
      }
      draft = null; prefill = null;
      if (keep) { stamp = { ...note, keep: true, placed: 1 }; placing = true; }
      else { stamp = null; placing = false; popupId = made.id; }   // show it in its bubble on the image
    }).catch(() => {});
  }
  async function reply(parent: number, body: string) {
    if (!detail) return;
    await guarded(async () => {
      const made = await api.create(detail!.manuscript, detail!.page, { kind: 'note', body, parent });
      annotations = [...annotations.filter((x) => x.id !== made.id), made];
    }).catch(() => {});
  }
  async function setTags(id: number, tags: string[]) {
    await guarded(async () => {
      const upd = await api.update(id, { tags });
      annotations = annotations.map((x) => (x.id === id ? upd : x));
    }).catch(() => {});
  }
</script>

<svelte:window onkeydown={(e) => {
  // F opens the page in every filter (and closes it again), unless someone is typing.
  if ((e.key === 'f' || e.key === 'F') && !e.ctrlKey && !e.metaKey && !e.altKey && !(e.target instanceof HTMLElement && e.target.closest('input, textarea, select, [contenteditable]'))) {
    if (route.view === 'filters') { if (route.m && route.p) go({ m: route.m, p: route.p }); e.preventDefault(); }
    else if (route.view === 'page' && route.m && route.p && detail) { openFilters(); e.preventDefault(); }
  }
  if (e.key === 'Escape') { if (navOpen) navOpen = false; placing = false; popupId = null; selectedItemKey = null; stamp = null; prefill = null; cropping = false; itemCropping = false; } }} />

{#if route.view === 'chat'}
  <div class="popout"><ChatPanel popout={true} /></div>
{:else}
<PwaBar />
<div class="app" class:has-sheet={sheetOpen} class:has-chat={assistantOpen && assistantAvailable} class:nav-hidden={navHidden} class:nav-forced={navForced} class:wide-view={route.view === 'lab' || route.view === 'explore' || route.view === 'filters' || route.view === 'compare'}>
  <aside class="nav" class:open={navOpen}>
    <LibraryNav {manuscripts} {pages} m={route.m} p={route.p} view={route.view} onPick={(m, p) => go({ m, p })} onClose={() => (navOpen = false)} />
  </aside>
  {#if navOpen}<button type="button" class="scrim" aria-label="Close library" onclick={() => (navOpen = false)}></button>{/if}

  <header class="top">
    <button type="button" class="icon menu" aria-label="Library" title="Show or hide the library" onclick={toggleNav}>&#9776;</button>
    {#if route.view === 'page'}
      <button type="button" class="icon" aria-label="Previous page" disabled={idx <= 0}
              onclick={() => route.m && go({ m: route.m, p: pages[idx - 1].page })}>&lsaquo;</button>
    {:else if route.m}
      <a class="icon back" href={`#/m/${encodeURIComponent(route.m)}${route.p ? `/p/${encodeURIComponent(route.p)}` : ''}`} aria-label="Back to the pages">&#x1F4C4;</a>
    {/if}
    <h1>{label || 'Manuscript workshop'}</h1>
    {#if route.view === 'page'}
      <button type="button" class="icon" aria-label="Next page" disabled={idx < 0 || idx >= pages.length - 1}
              onclick={() => route.m && go({ m: route.m, p: pages[idx + 1].page })}>&rsaquo;</button>
      <button type="button" class="icon add" class:armed={placing} aria-label={placing ? 'Cancel adding a note' : 'Add a note: then tap a spot on the page'} aria-pressed={placing} disabled={!detail}
              title="Add note: press, then tap the spot on the page" onclick={() => { if (placing) endStamp(); else { placing = true; popupId = null; } }}>+</button>
      <button type="button" class="icon research-button" class:on={researchOpen} aria-label={`Page research: ${pageFindings.length} findings, ${pageTests.length} tests`} aria-pressed={researchOpen}
              onclick={() => { researchOpen = !researchOpen; if (researchOpen) { closeSheet(); countsOpen = false; itemsOpen = false; } }}>
        &#9733;{#if pageFindings.length + pageTests.length > 0}<span class="badge">{pageFindings.length + pageTests.length}</span>{/if}
      </button>
      <button type="button" class="icon items-button" class:on={itemsOpen} data-test="items-drawer-btn" aria-label={`Saved items shelf: ${savedItems.length} items`} aria-pressed={itemsOpen} title="Items shelf: cropped motifs, tags, connections & side-by-side compare"
              onclick={() => { itemsOpen = !itemsOpen; if (itemsOpen) { closeSheet(); countsOpen = false; researchOpen = false; } }}>
        📌{#if savedItems.length > 0}<span class="badge">{savedItems.length}</span>{/if}
      </button>
      <button type="button" class="icon tags-button" class:on={paletteOpen} aria-label="Tag palette" aria-pressed={paletteOpen} title="Tags: tap or drag onto the page"
              onclick={() => (paletteOpen = !paletteOpen)}>&#x1F3F7;</button>
      <button type="button" class="icon tools-button" class:on={toolsOpen || textMode !== 'off' || overlayMetas.some((o) => overlayPrefs[o.layer]?.on)} aria-label="Text overlay and image tools" aria-expanded={toolsOpen}
              onclick={() => (toolsOpen = !toolsOpen)}>Aa</button>
      {#if counts}<button type="button" class="icon counts-button" class:on={countsOpen} aria-label="Counts" aria-pressed={countsOpen}
              onclick={() => { countsOpen = !countsOpen; if (countsOpen) { closeSheet(); researchOpen = false; itemsOpen = false; } }}>#</button>{/if}
    {:else if route.view === 'compare'}
      <button type="button" class="icon items-button" class:on={itemsOpen} data-test="items-drawer-btn" aria-label={`Saved items shelf: ${savedItems.length} items`} aria-pressed={itemsOpen} title="Items shelf"
              onclick={() => (itemsOpen = !itemsOpen)}>
        📌{#if savedItems.length > 0}<span class="badge">{savedItems.length}</span>{/if}
      </button>
    {/if}
    {#if assistantAvailable}<button type="button" class="icon assistant-button" class:on={assistantOpen} aria-label="Assistant chat" aria-pressed={assistantOpen} onclick={() => (assistantOpen = !assistantOpen)}>AI</button>{/if}
    <span class="live" class:off={!connected} role="status" aria-label={connected ? 'Live updates connected' : 'Live updates reconnecting'}></span>
  </header>

  <main class="stage" class:split={sideBySide}>
    {#if loadError}<p class="msg" role="alert">{loadError}</p>{/if}
    {#if stamp && route.view === 'page'}
      <div class="stampbar" role="status">
        <span class="what">{stamp.keep ? 'Stamping' : stamp.instant || stamp.template ? 'Tag' : 'Copy'}: <b>“{preview(stamp.body)}”</b>{stamp.keep ? ` · ${stamp.placed} placed` : ''}<br />
          <small>{stamp.template ? 'Tap the spot; a short form asks for the details.' : stamp.keep ? 'Every tap on the page drops this note.' : stamp.instant ? 'Tap the spot to place it.' : 'Tap the spot for the copy; you can edit it before saving.'}</small></span>
        {#if !stamp.keep}<button type="button" onclick={() => (stamp = stamp && { ...stamp, keep: true })}>Keep placing</button>{/if}
        <button type="button" class="done" onclick={endStamp}>{stamp.keep ? 'Done' : 'Cancel'}</button>
      </div>
    {/if}
    {#if route.view === 'page' && detail && textMode === 'overlay' && textLayer && !layerHasBoxes}
      <p class="nopos" role="status">No line positions for this page yet: showing the text beside the image. The Aa menu lists the pages that have them.</p>
    {/if}
    {#if route.view === 'research' && route.m}
      <ResearchView m={route.m} findings={allFindings} loading={allLoading} />
    {:else if route.view === 'lab' && route.m}
      <SymbolLab m={route.m} {pages} compKey={route.t} onOpen={(k) => route.m && go({ m: route.m, view: 'lab', t: k })}
                 onDrawOnPage={(p) => route.m && go({ m: route.m, p })}
                 onAsk={(k) => { if (route.m) { go({ m: route.m, view: 'lab', t: k }); assistantOpen = true; } }}
                 onAskEquation={(k) => { if (route.m) { labEquation = `${route.m}/${k}`; assistantOpen = true; } }} />
    {:else if route.view === 'filters' && route.m && route.p}
      {#key `${route.m}/${route.p}`}
        <FiltersView m={route.m} p={route.p} l={route.l ?? null} c={route.c ?? null} onRoute={filtersRoute} />
      {/key}
    {:else if route.view === 'explore' && route.m}
      <Explore m={route.m} sub={route.t} />
    {:else if route.view === 'tests' && route.m}
      <TestsView m={route.m} manuscript={currentMs} t={route.t} findingsCount={allFindings.length} pagesCount={pages.length} />
    {:else if route.view === 'compare' && route.m}
      <CompareView m={route.m} {pages} items={savedItems} links={itemLinks}
                   targetA={compareTargetA} targetB={compareTargetB}
                   onChangeTargets={(a, b) => route.m && go({ m: route.m, view: 'compare', a: encodeCompareTarget(a), b: encodeCompareTarget(b) })}
                   onUpdateItem={updateSavedItem}
                   onOpenPage={goToItemPage} />
    {:else if detail}
      <div class="viewer-slot">
        {#key `${detail.manuscript}/${detail.page}/${detail.image.sha256}`}
          <PageViewer bind:this={viewer} {detail} annotations={[...markers, ...findingMarkers]} {selectedId} {focus} onSelect={select} onLongPress={startNew}
                      {textLayer} overlay={shownMode === 'overlay'} {opacity} {highlight} onLine={pickLine} {fontFamily} {fontCov} {fontBorrowed} bind:contrast bind:mirror
                      {placing} onPlace={place} {popup} canEdit={!!popup && popup.author === me}
                      onPopupClose={() => (popupId = null)} onOpenThread={openThread} onEdit={editNote} onDelete={deleteNote}
                      onCopy={copyNote} quietPlacing={!!stamp} {palette} onPreset={presetFrom} onDropTag={dropTag}
                      {cropping} onCropDone={cropDone}
                      bind:itemCropping {pageItems} allItems={savedItems} allLinks={itemLinks} {pages}
                      {selectedItemKey} onSelectItem={(k) => { selectedItemKey = k; if (k) popupId = null; }}
                      onSaveItem={saveNewItem} onUpdateItem={updateSavedItem}
                      onCreateLink={createItemLink} onDeleteLink={deleteItemLink}
                      onGoPage={goToItemPage} onCompare={openCompare}
                      overlays={overlayMetas} {overlayPrefs} onOverlayInfo={(l, i) => (overlayInfo[l] = i)} onMarkWrong={markOverlayWrong}
                      onOpenChat={() => { assistantAvailable = true; assistantOpen = true; }} />
        {/key}
      </div>
      <button type="button" class="filters-pill" data-test="filters-button" aria-label="Filters: view this page in every filter (F)" title="View this page in every filter (F)" onclick={openFilters}>
        <span aria-hidden="true">◐</span> Filters <kbd aria-hidden="true">F</kbd></button>
      {#if sideBySide}<div class="text-slot"><TextPane layer={textLayer} {highlight} {fontFamily} {fontLabel} {fontCov} {fontBorrowed} fontOptions={alphaLayer ? [] : fontOpts} bind:fontChoice alphabets={alphaLayers} bind:alphabet onLine={pickLine} onlyUnboxed={unboxedOnly} /></div>{/if}
      {#if paletteOpen && palette}
        <div class="palette-slot">
          <TagPalette {palette} bind:keep={paletteKeep} armed={stamp?.body ?? null} onPick={pickTag} onSave={savePalette} onClose={() => (paletteOpen = false)} />
        </div>
      {/if}
      {#if toolsOpen}
        <div class="tools-slot"><ViewTools layers={baseLayers} alphabets={alphaLayers} bind:alphabet {overlayPages} m={route.m ?? ''} onFilters={() => { toolsOpen = false; if (route.m && route.p) go({ m: route.m, p: route.p, view: 'filters' }); }} onCrop={() => { toolsOpen = false; cropping = true; itemCropping = false; placing = false; }} onCropItem={() => { toolsOpen = false; itemCropping = true; cropping = false; placing = false; }} onPick={(p) => { toolsOpen = false; route.m && go({ m: route.m, p }); }} overlays={overlayMetas} {overlayPrefs} {overlayInfo} onOverlayPref={setOverlayPref} fontOptions={alphaLayer ? [] : fontOpts} {fontLabel} bind:fontChoice bind:layerId bind:mode={textMode} bind:opacity bind:contrast bind:mirror onClose={() => (toolsOpen = false)} /></div>
      {/if}
    {:else if !loadError}
      <p class="msg">{manuscripts.length === 0 ? 'No manuscripts imported yet.' : 'Choose a page from the library.'}</p>
    {/if}
  </main>

  {#if route.view === 'page' || route.view === 'compare'}
    {#if sheetMode === null && itemsOpen && route.m}
      <div class="sheet-slot">
        <ItemsDrawer m={route.m} {pages} currentPage={route.view === 'page' ? route.p : null}
                     items={savedItems} links={itemLinks} {palette}
                     onStartCrop={() => { itemsOpen = false; itemCropping = true; cropping = false; placing = false; }}
                     onUpdateItem={updateSavedItem} onDeleteItem={deleteSavedItem}
                     onCreateLink={createItemLink} onDeleteLink={deleteItemLink}
                     onGoPage={goToItemPage} onCompare={openCompare}
                     onClose={() => (itemsOpen = false)} />
      </div>
    {:else if route.view === 'page' && sheetMode === null && researchOpen && route.m}
      <div class="sheet-slot">
        <PagePanel m={route.m} page={route.p ?? ''} {label} findings={pageFindings} tests={pageTests} bind:tab={researchTab} onClose={() => (researchOpen = false)} />
      </div>
    {:else if route.view === 'page' && sheetMode === null && countsOpen && counts}
      <div class="sheet-slot">
        {#key counts.page}<CountsSheet m={route.m ?? ''} {counts} onFieldsChanged={refreshCounts} counted={countedPages} total={countsExport?.pages_total ?? 0} onClose={() => (countsOpen = false)}
                     onSave={saveCount} onNext={nextCounted} error={countsError} />{/key}
      </div>
    {/if}
    {#if route.view === 'page' && sheetMode}
      <div class="sheet-slot">
        {#key draft}<NoteSheet mode={sheetMode} {root} {replies} {prefill} {recent} onCopy={copyNote} {palette} onFields={saveFields} onClose={() => { closeSheet(); if (stamp && !stamp.keep) endStamp(); }} onCreate={create} onReply={reply} onTags={setTags} error={sheetError} />{/key}
      </div>
    {/if}
  {/if}
  {#if assistantOpen && assistantAvailable}
    <div class="chat-dock">
      <ChatPanel pageId={detail && route.view === 'page' ? `${detail.manuscript}/${detail.page}` : null} composition={labComposition} equation={route.view === 'lab' ? labEquation : null} onClose={() => (assistantOpen = false)} onPopOut={popOut} />
    </div>
  {/if}
</div>
{/if}
<ConceptLayer m={route.m} />

<style>
  :global(:root) {
    --bg: #0e0c0a; --panel: #1a1612; --panel-2: #262019; --line: #3a3128; --text: #f1e9da; --muted: #b3a690;
    --accent: #e8b04b; --focus: #6cc4ff;
    --human: #ffcf4d; --agent: #46d6c8; --model: #d68bff; --ring: #fff;
    color-scheme: dark;
  }
  :global(html, body) { margin: 0; height: 100%; background: var(--bg); color: var(--text); font: 16px/1.4 system-ui, -apple-system, 'Segoe UI', sans-serif; overscroll-behavior: none; overflow: hidden; }
  :global(#app) { height: 100%; overflow: hidden; }
  :global(*) { -webkit-tap-highlight-color: transparent; }

  .app { height: 100vh; height: 100svh; height: 100dvh; display: grid; grid-template-rows: auto minmax(0, 1fr); grid-template-columns: 1fr; position: relative; overflow: hidden; }
  .top { display: flex; align-items: center; gap: 6px; padding: 6px 8px; padding-top: max(6px, env(safe-area-inset-top)); background: var(--panel); border-bottom: 1px solid var(--line); z-index: 2; }
  h1 { flex: 1; margin: 0; font-size: 1.05rem; text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .icon { width: 48px; height: 48px; flex: none; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 1.5rem; cursor: pointer; }
  .icon:disabled { opacity: 0.35; cursor: default; }
  .icon:focus-visible, .scrim:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .add { background: var(--accent); color: #17120b; font-weight: 700; border-color: var(--accent); }
  .add.armed { background: #fff; color: #17120b; box-shadow: 0 0 0 3px var(--accent); }
  .live { width: 10px; height: 10px; border-radius: 50%; background: #5fd38d; flex: none; margin: 0 6px; }
  .live.off { background: #e0644f; }
  .stage { position: relative; min-height: 0; min-width: 0; max-width: 100%; overflow: hidden; }
  .filters-pill { position: absolute; z-index: 6; left: 10px; bottom: max(10px, env(safe-area-inset-bottom)); min-height: 44px; padding: 0 14px; display: flex; align-items: center; gap: 6px; border-radius: 22px; border: 1px solid var(--accent); background: var(--panel); color: var(--text); font: inherit; font-weight: 700; cursor: pointer; box-shadow: 0 4px 14px rgba(0, 0, 0, 0.5); }
  .filters-pill:hover { background: var(--accent); color: #17120b; }
  .filters-pill kbd { font: 600 0.7rem system-ui; border: 1px solid currentColor; border-radius: 4px; padding: 0 5px; opacity: 0.7; }
  @media (hover: none) { .filters-pill kbd { display: none; } }
  .stage.split .filters-pill { display: none; }
  .msg { margin: 24px 16px; color: var(--muted); }

  /* Phone: library is a drawer, notes a bottom sheet. */
  .nav { position: fixed; z-index: 20; top: 0; bottom: 0; left: 0; width: min(86vw, 340px); transform: translateX(-102%); transition: transform 0.2s ease; box-shadow: 4px 0 24px rgba(0, 0, 0, 0.6); }
  .nav.open { transform: none; }
  .scrim { position: fixed; inset: 0; z-index: 15; border: 0; background: rgba(0, 0, 0, 0.55); }
  .popout { height: 100dvh; }
  /* the keyboard shrank only the visual viewport: the shell takes what is visible (lib/viewport.ts) */
  :global(html.vv) .app, :global(html.vv) .popout { height: var(--app-h); }
  .chat-dock { position: fixed; z-index: 30; inset: 0; background: var(--panel); }
  .viewer-slot { position: absolute; inset: 0; }
  .stage.split { display: grid; grid-template-rows: 1fr 1fr; }
  .stage.split .viewer-slot, .stage.split .text-slot { position: relative; inset: auto; min-height: 0; }
  .text-slot { border-top: 2px solid var(--line); min-height: 0; }
  .palette-slot { position: fixed; z-index: 12; left: 0; right: 0; bottom: 0; height: 55dvh; display: flex; }
  .palette-slot :global(.pal) { flex: 1; border-radius: 16px 16px 0 0; }
  .tags-button { font-size: 1.2rem; }
  .tags-button.on { background: var(--accent); color: #17120b; border-color: var(--accent); }
  @media (min-width: 900px) {
    .palette-slot { position: absolute; z-index: 5; left: 8px; right: auto; top: 8px; bottom: 8px; height: auto; width: clamp(240px, 24vw, 340px); }
    .palette-slot :global(.pal) { border-radius: 12px; }
  }
  .stampbar { position: absolute; z-index: 6; left: 8px; right: 70px; top: 8px; display: flex; gap: 6px; align-items: center; flex-wrap: wrap;
              background: var(--accent); color: #17120b; border-radius: 12px; padding: 8px 10px; box-shadow: 0 4px 14px rgba(0,0,0,.5); }
  .stampbar .what { flex: 1 1 160px; font-size: 0.9rem; overflow-wrap: anywhere; }
  .stampbar button { min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid #17120b; background: #fff; color: #17120b; font-weight: 700; cursor: pointer; }
  .stampbar .done { background: #17120b; color: #fff; }
  .tools-slot { position: absolute; z-index: 14; right: 8px; left: auto; top: 8px; max-width: calc(100vw - 16px); max-height: calc(100% - 16px); overflow-y: auto; overscroll-behavior: contain; border-radius: 12px; }
  .nopos { position: absolute; z-index: 4; left: 50%; top: 8px; transform: translateX(-50%); margin: 0; width: min(92%, 520px); box-sizing: border-box;
           background: var(--accent); color: #17120b; padding: 8px 12px; border-radius: 10px; font-weight: 600; font-size: 0.85rem; text-align: center; box-shadow: 0 4px 14px rgba(0,0,0,.5); }
  @media (min-width: 900px) { .stage.split .nopos { left: 25%; width: min(46%, 420px); } }
  .back { display: grid; place-items: center; text-decoration: none; font-size: 1.2rem; }
  .research-button, .tools-button, .items-button { position: relative; font-size: 1.05rem; font-weight: 700; }
  .research-button.on, .tools-button.on, .assistant-button.on, .items-button.on { background: var(--accent); color: #17120b; border-color: var(--accent); }
  .badge { position: absolute; top: -4px; right: -4px; min-width: 18px; height: 18px; border-radius: 9px; background: var(--agent); color: #111; font-size: 0.7rem; display: grid; place-items: center; padding: 0 3px; }
  .counts-button { font-weight: 700; }
  .counts-button.on { background: var(--accent); color: #17120b; border-color: var(--accent); }
  .assistant-button { font-size: 0.9rem; font-weight: 700; }
  .sheet-slot { position: fixed; z-index: 10; left: 0; right: 0; bottom: 0; max-height: 62dvh; height: 62dvh; border-top: 1px solid var(--line); border-radius: 16px 16px 0 0; overflow: hidden; box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.5); padding-bottom: env(safe-area-inset-bottom); background: var(--panel); }

  @media (max-width: 899px) {
    .top { gap: 4px; padding: 4px 6px; padding-top: max(4px, env(safe-area-inset-top)); flex-wrap: wrap; max-width: 100%; box-sizing: border-box; }
    .icon { width: 34px; height: 36px; font-size: 1.05rem; border-radius: 9px; }
    .assistant-button, .tools-button { font-size: 0.8rem; }
    h1 { font-size: 0.92rem; min-width: 80px; flex: 1 1 100px; text-align: left; padding: 0 4px; }
    .live { margin: 0 2px; }
    .filters-pill { left: 6px; bottom: max(6px, env(safe-area-inset-bottom)); min-height: 36px; padding: 0 11px; font-size: 0.82rem; border-radius: 18px; }
  }
  @media (min-width: 900px) {
    /* Panel widths follow the screen; the page image takes what is left. */
    .app { --navw: clamp(200px, 17vw, 300px); --sheetw: clamp(290px, 25vw, 400px); --chatw: clamp(300px, 27vw, 440px);
           grid-template-columns: var(--navw) minmax(0, 1fr); }
    .app.nav-hidden { --navw: 0px; }
    .app.nav-hidden .nav { display: none; }
    /* Laptop widths: the library steps aside while a side panel is open (the menu button brings it back). */
    @media (max-width: 1439px) {
      .app.has-sheet:not(.nav-forced), .app.has-chat:not(.nav-forced), .app.wide-view:not(.nav-forced) { --navw: 0px; }
      .app.has-sheet:not(.nav-forced) .nav, .app.has-chat:not(.nav-forced) .nav, .app.wide-view:not(.nav-forced) .nav { display: none; }
    }
    .app.has-sheet { grid-template-columns: var(--navw) minmax(0, 1fr) var(--sheetw); }
    .app.has-chat { grid-template-columns: var(--navw) minmax(0, 1fr) var(--chatw); }
    .app.has-sheet.has-chat { grid-template-columns: var(--navw) minmax(0, 1fr) var(--sheetw) var(--chatw); }
    .chat-dock { position: static; grid-row: 1 / 3; border-left: 1px solid var(--line); min-height: 0; min-width: 0; }
    .app.has-chat .chat-dock { grid-column: 3; }
    .app.has-sheet.has-chat .chat-dock { grid-column: 4; }
    .stage.split { grid-template-rows: none; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .text-slot { border-top: 0; border-left: 2px solid var(--line); }
    .nav { position: static; grid-row: 1 / 3; grid-column: 1; transform: none; width: auto; box-shadow: none; border-right: 1px solid var(--line); min-height: 0; min-width: 0; overflow: hidden; }
    .top { grid-column: 2; min-width: 0; }
    .stage { grid-column: 2; grid-row: 2; }
    .scrim { display: none; }
    .sheet-slot { position: static; grid-column: 3; grid-row: 1 / 3; height: auto; max-height: none; border: 0; border-left: 1px solid var(--line); border-radius: 0; box-shadow: none; padding: 0; min-height: 0; min-width: 0; }
  }
  /* Long words and pasted text wrap instead of widening anything. */
  :global(textarea) { overflow-wrap: anywhere; word-break: break-word; }
  :global(input, textarea, select) { max-width: 100%; }
  :global(p, li, dd, td, h1, h2, h3) { overflow-wrap: anywhere; }
  @media (prefers-reduced-motion: reduce) { .nav { transition: none; } }
</style>
