<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, ApiError, type Page } from '../lib/api';
  import {
    CANVAS, History, LazyMap, MAX_SCALE, baseSize, localToCanvas, compositionSvg, effectiveBBox, inkBBox, inkLocal, keepPivot, newLayer, normalizeSymbolSvg, padSymbolFrame, placeNew, safeCanvasSvg, slugKey, snap, svgUrl, thumbSvg, transform,
    type Composition, type Crop, type Layer, type SymbolItem, type SymbolSet,
  } from '../lib/lab';
  import { DRIFT_PX, LONG_PRESS_MS, handleDelta, isDoubleTap, panView, pinchView, toCanvasPt, zoomAt, type PressPoint, type Rect, type View } from '../lib/gestures';
  import { gridWindow } from '../lib/virtual';
  import { isSafeColour } from '../lib/overlay';
  import type { Years } from '../lib/years';
  import { DATE_MAX, DATE_MIN, PRESET, compareByDate, dateBadge, isFaulty, passesFilter, rangeOf, safeUrl, yearsOf } from '../lib/provenance';
  import { matchSymbolScore } from '../lib/symbol-picker';
  import EquationPanel from './EquationPanel.svelte';
  import SymbolBrowser from './SymbolBrowser.svelte';
  import { stitchPage, stitchPlan, type IiifTileInfo } from '../lib/hipage';

  let { m, pages = [], compKey, onOpen, onDrawOnPage = () => {}, onAsk, onAskEquation = () => {} }: {
    m: string; pages?: Page[]; compKey: string | null;
    onOpen: (key: string | null) => void;          // show a saved composition (updates the URL)
    onDrawOnPage?: (page: string) => void;         // open a folio with a symbol overlay from Symbol Lab
    onAsk: (key: string) => void;                  // open the assistant with this composition attached
    onAskEquation?: (key: string) => void;         // … or with this equation attached
  } = $props();
  const appVersion = (import.meta as any).env?.VITE_APP_VERSION ?? 'v0.1.0';
  let folioTarget = $state('');
  // The URL names a composition (#/m/<m>/lab/<key>) or an equation (#/m/<m>/lab/eq:<key>).
  const eqKey = $derived(compKey?.startsWith('eq:') ? compKey.slice(3) : null);
  const canvasKey = $derived(compKey?.startsWith('eq:') ? null : compKey);
  const store = {
    get: (k: string) => { try { return localStorage.getItem(k); } catch { return null; } },
    set: (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* no storage */ } },
    del: (k: string) => { try { localStorage.removeItem(k); } catch { /* no storage */ } },
  };
  // The last mode used comes back on reload (unless the URL names a composition or an equation).
  let mode = $state<'canvas' | 'equation'>(store.get('ws-lab-mode') === 'equation' ? 'equation' : 'canvas');
  $effect(() => { if (eqKey) mode = 'equation'; else if (canvasKey) mode = 'canvas'; });
  $effect(() => { store.set('ws-lab-mode', mode); });
  let eqPanel: EquationPanel | undefined = $state();
  let compsFull = $state<{ key: string; data: Composition }[]>([]);

  let sets = $state<SymbolSet[]>([]);
  let layers = $state<Layer[]>([]);
  let selected = $state<number[]>([]);
  let crop = $state<Crop | null>(null);
  let cropImg = $state<{ url: string; w: number; h: number } | null>(null);
  let name = $state('');
  let notes = $state('');
  let comps = $state<{ key: string; name: string }[]>([]);
  let filter = $state('');
  let setFilter = $state('');
  let showArchived = $state(store.get('ws-lab-archived') === '1');
  $effect(() => { store.set('ws-lab-archived', showArchived ? '1' : '0'); });
  let multi = $state(false);
  let status = $state<string | null>(null);
  let error = $state<string | null>(null);
  let setsLoading = $state(false);
  let setsError = $state<string | null>(null);
  let tab = $state<'symbols' | 'layer' | 'file'>('symbols');
  let svgEl: SVGSVGElement | undefined = $state();
  let root: HTMLElement | undefined = $state();
  let nameEl: HTMLInputElement | undefined = $state();
  const history = new History<Layer[]>();
  let histTick = $state(0);   // re-evaluates the undo/redo buttons

  // ---- layout: the Lab sizes itself to its own box (a phone folded, unfolded, turned or half-open).
  //  The app shell is exactly the screen; nothing in the Lab ever scrolls the page.
  //  sheet: cover screen upright. The canvas fills the box; the picker and the file panel are
  //         bottom sheets over it (peek / half / full); layer controls are a bar, a chip strip
  //         and a small fine-tune popover.
  //  side:  canvas with one tabbed side panel (turned, unfolded, tabletop): no sheet.
  //  wide:  symbol browser | canvas | panel (desktop)
  let box = $state({ w: 1200, h: 800 });
  const layout = $derived<'sheet' | 'side' | 'wide'>(box.w >= 1100 ? 'wide' : box.w >= 600 && box.w >= box.h * 0.8 ? 'side' : box.w >= 760 ? 'side' : 'sheet');
  let sheetOf = $state<null | 'symbols' | 'file'>(null);   // what the bottom sheet shows ("sheet" layout only)
  let snapAt = $state<'peek' | 'half' | 'full'>('half');
  let sheetDrag = $state<{ y0: number; h0: number; h: number } | null>(null);
  const snapPx = $derived({ peek: Math.round(Math.min(340, Math.max(220, box.h * 0.4))), half: Math.round(box.h * 0.6), full: Math.max(200, box.h - 8) });
  const sheetPx = $derived(sheetDrag ? sheetDrag.h : snapPx[snapAt]);
  const sheetOn = $derived(layout === 'sheet' && sheetOf !== null);
  let ftOpen = $state(false);          // the fine-tune popover
  $effect(() => {   // the browser never shows twice: in "wide" it has its own column
    if (layout === 'wide' && tab === 'symbols' && mode === 'canvas') tab = 'layer';
  });
  $effect(() => { if (layout !== 'sheet') sheetOf = null; });
  $effect(() => { if (mode === 'equation') { tab = 'symbols'; ftOpen = false; if (untrack(() => sheetOf) === 'file') sheetOf = null; } });
  $effect(() => { if (selected.length !== 1) ftOpen = false; });
  function openSheet(what: 'symbols' | 'file', at: 'peek' | 'half' | 'full' = 'half') {
    if (layout !== 'sheet') { tab = what === 'symbols' && layout === 'wide' ? 'layer' : what; return; }
    sheetOf = what; snapAt = at; ftOpen = false;
  }
  function showTab(t: typeof tab) { tab = t; }
  function grabDown(e: PointerEvent) {
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    sheetDrag = { y0: e.clientY, h0: sheetPx, h: sheetPx };
  }
  function grabMove(e: PointerEvent) {
    if (!sheetDrag) return;
    sheetDrag = { ...sheetDrag, h: Math.max(120, Math.min(snapPx.full, sheetDrag.h0 - (e.clientY - sheetDrag.y0))) };
  }
  function grabUp() {
    if (!sheetDrag) return;
    const d = sheetDrag;
    sheetDrag = null;
    if (Math.abs(d.h - d.h0) < 6) { snapAt = snapAt === 'peek' ? 'half' : snapAt === 'half' ? 'full' : 'peek'; return; }   // a tap steps through
    if (d.h < snapPx.peek * 0.6) { sheetOf = null; return; }   // pulled down past peek: close
    const near = (['peek', 'half', 'full'] as const).map((k) => [k, Math.abs(snapPx[k] - d.h)] as const).sort((a, b) => a[1] - b[1]);
    snapAt = near[0][0];
  }

  // ---- symbol browser
  const items = $derived(new Map(sets.flatMap((s) => s.items).map((i) => [i.key, i])));
  // Each symbol's image URL, encoded once per load (not on every render).
  const urls = $derived(new LazyMap(items, (i) => svgUrl(safeCanvasSvg(i))));
  const thumbs = $derived(new LazyMap(items, (i) => svgUrl(thumbSvg(i))));
  const years = $derived(new Map<string, Years | null>(sets.flatMap((s) => s.items).map((i) => [i.key, yearsOf(i.provenance)])));
  const one = $derived(selected.length === 1 ? layers[selected[0]] : null);
  const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));
  function record() { history.push(layers); histTick++; }
  function undo() { const s = history.undo(layers); if (s) { layers = s; selected = []; histTick++; } }
  function redo() { const s = history.redo(layers); if (s) { layers = s; selected = []; histTick++; } }

  // ---- messages: a short toast over the canvas
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!status) return;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (status = null), 2600);
  });

  async function loadSets() {
    const target = m;
    setsLoading = true;
    setsError = null;
    try {
      let got: SymbolSet[];
      try {
        got = await api.symbols(target);
      } catch {
        await new Promise((r) => setTimeout(r, 1200));
        got = await api.symbols(target);
      }
      if (target !== m) return;
      sets = got;
    } catch (e) {
      if (target === m) setsError = errText(e);
    } finally {
      if (target === m) setsLoading = false;
    }
  }
  async function loadComps() {
    const c = await api.compositions(m).catch(() => []);
    comps = c.map((x) => ({ key: x.key, name: x.data.name }));
    compsFull = c.map((x) => ({ key: x.key, data: x.data }));
    return c;
  }

  // ---- saving: a draft on this device after every change, the server copy on Save
  //      (and, for a composition that already has a name, a few seconds after the last change)
  const draftKey = $derived(`ws-lab-draft:${m}`);
  const comp = (): Composition => ({ name: name.trim() || 'untitled', notes, layers, crop });
  const snapshot = () => JSON.stringify({ name: name.trim(), notes, layers, crop });
  let lastSaved = $state(JSON.stringify({ name: '', notes: '', layers: [], crop: null }));
  let saving = $state(false);
  let saveFailed = $state(false);
  let opened = $state(false);      // the composition (or draft) is loaded: drafts may be written
  const dirty = $derived(opened && snapshot() !== lastSaved);
  const saveState = $derived.by(() => {
    if (saving) return { cls: 'busy', text: 'Saving…' };
    if (saveFailed && dirty) return { cls: 'warn', text: 'Not saved · kept on this device' };
    if (canvasKey && !dirty) return { cls: 'ok', text: 'Saved ✓' };
    if (canvasKey) return { cls: 'warn', text: 'Unsaved · autosaving' };
    if (layers.length) return { cls: 'warn', text: 'Draft on this device' };
    return null;
  });
  let firstOpen = true;
  async function openComp(key: string | null) {
    opened = false;
    const restore = firstOpen;
    firstOpen = false;
    let draft: { key: string | null; name: string; notes: string; layers: Layer[]; crop: Crop | null } | null = null;
    try { draft = JSON.parse(store.get(draftKey) ?? 'null'); } catch { draft = null; }
    if (!key) {
      layers = []; crop = null; name = ''; notes = ''; selected = [];
      lastSaved = snapshot();
      if (restore && draft && draft.key === null && draft.layers?.length) {
        layers = draft.layers; name = draft.name ?? ''; notes = draft.notes ?? ''; crop = draft.crop ?? null;
        status = 'Restored your unsaved draft.';
      }
      opened = true;
      return;
    }
    const c = (await loadComps()).find((x) => x.key === key);
    if (!c) { error = `No composition "${key}"`; opened = true; return; }
    layers = c.data.layers.map((l) => ({ ...newLayer(l.symbol), ...l }));
    crop = c.data.crop ? { ...c.data.crop, opacity: c.data.crop.opacity ?? 0.5, mode: c.data.crop.mode ?? 'under' } : null;
    name = c.data.name; notes = c.data.notes; selected = [];
    lastSaved = snapshot();
    if (draft && draft.key === key && draft.layers && JSON.stringify({ name: draft.name, notes: draft.notes, layers: draft.layers, crop: draft.crop }) !== lastSaved) {
      layers = draft.layers; name = draft.name ?? name; notes = draft.notes ?? notes; crop = draft.crop ?? null;
      status = 'Restored unsaved changes from this device.';
    }
    opened = true;
  }
  $effect(() => { const k = canvasKey; untrack(() => openComp(k)); });
  $effect(() => {   // the draft follows every change
    const s = snapshot(), k = canvasKey;
    if (!opened) return;
    const t = setTimeout(() => {
      if (s === lastSaved) store.del(draftKey);
      else store.set(draftKey, JSON.stringify({ key: k, ...JSON.parse(s), t: Date.now() }));
    }, 250);
    return () => clearTimeout(t);
  });
  $effect(() => {   // a named composition saves itself a few seconds after the last change
    if (!dirty || !canvasKey || gestureOn || saveFailed) return;
    void snapshot();
    const t = setTimeout(() => save(false, true), 4000);
    return () => clearTimeout(t);
  });
  onMount(() => {
    const back = () => { if (saveFailed) saveFailed = false; };   // back online: try again
    addEventListener('online', back);
    return () => removeEventListener('online', back);
  });

  // The page crop: the largest image the page has, cut to the crop box.
  $effect(() => {
    const c = crop;
    cropImg = null;
    if (!c) return;
    const tiles = `/iiif/${encodeURIComponent(m)}/${encodeURIComponent(c.page)}`;
    let live = true;
    Promise.all([api.page(m, c.page), api.info(tiles)]).then(async ([d, info]) => {
      // Small listed size first (instant), then the page stitched from tiles: half, then full resolution.
      const w = Math.max(...(info.sizes ?? []).map((s) => s.width));
      if (Number.isFinite(w) && live) cropImg = { url: `${tiles}/full/${w},/0/default.jpg`, w: d.image.width, h: d.image.height };
      const ti = info as unknown as IiifTileInfo;
      if (!ti.width || !ti.tiles?.length) return;
      for (const sc of stitchPlan(ti)) {
        const sp = await stitchPage(tiles, ti, sc);
        if (!live) return;
        cropImg = { url: sp.url, w: d.image.width, h: d.image.height };
      }
    }).catch(() => {});
    return () => { live = false; };
  });

  onMount(() => {
    loadSets(); loadComps();
    try {   // a crop sent from the page viewer
      const raw = sessionStorage.getItem('ws-lab-crop');
      if (raw) { const c = JSON.parse(raw); if (c.m === m) crop = { page: c.page, x: c.x, y: c.y, w: c.w, h: c.h, opacity: 0.5, mode: 'under' }; sessionStorage.removeItem('ws-lab-crop'); }
    } catch { /* no storage */ }
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest('input, textarea, select')) return;
      if (e.key === 'Escape' && actionFor !== null) { actionFor = null; return; }
      if (e.key === 'Escape' && ftOpen) { ftOpen = false; return; }
      if (e.key === 'Escape' && sheetOf) { sheetOf = null; return; }
      if (mode !== 'canvas') return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') { e.preventDefault(); e.shiftKey ? redo() : undo(); }
      else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'y') { e.preventDefault(); redo(); }
      else if ((e.ctrlKey || e.metaKey) && e.key === '0') { e.preventDefault(); resetView(); }
      else if ((e.key === 'Delete' || e.key === 'Backspace') && selected.length) { e.preventDefault(); remove(); }
    };
    addEventListener('keydown', key);
    const ro = new ResizeObserver(() => {
      if (root) { const r = root.getBoundingClientRect(); box = { w: Math.round(r.width), h: Math.round(r.height) }; }
      if (svgEl) { const r = svgEl.getBoundingClientRect(); stagePx = Math.max(1, Math.min(r.width, r.height)); svgBox = { w: r.width, h: r.height }; }
    });
    if (root) ro.observe(root);
    return () => { removeEventListener('keydown', key); ro.disconnect(); };
  });
  $effect(() => {   // the canvas element comes and goes with the mode
    const el = svgEl;
    if (!el) return;
    const ro = new ResizeObserver(() => { const r = el.getBoundingClientRect(); stagePx = Math.max(1, Math.min(r.width, r.height)); svgBox = { w: r.width, h: r.height }; });
    ro.observe(el);
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (selected.length > 0 && (e.shiftKey || e.altKey)) {
        const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
        pivot((l) => ({ scale: clampScale(l.scale * factor) }));
        return;
      }
      view = zoomAt(view, el.getBoundingClientRect(), e.clientX, e.clientY, e.deltaY < 0 ? 1.15 : 1 / 1.15, CANVAS);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => { ro.disconnect(); el.removeEventListener('wheel', wheel); };
  });

  // ---- the view: pinch on the empty canvas (or the wheel, or the buttons) zooms; one finger pans
  let view = $state<View>({ x: 0, y: 0, w: CANVAS });
  let stagePx = $state(400);
  let svgBox = $state({ w: 400, h: 400 });
  /** Where the turn-and-size handle goes (px in the canvas box): off the selection's top-right corner, kept on screen. */
  const handleAt = $derived.by(() => {
    if (!one || one.hidden) return null;
    const it = items.get(one.symbol);
    if (!it) return null;
    const hb = hitBox(one);
    const side = Math.max(1, Math.min(svgBox.w, svgBox.h)), ox = (svgBox.w - side) / 2, oy = (svgBox.h - side) / 2;
    const scr = (p: { x: number; y: number }) => { const c = localToCanvas(one, p); return { x: ox + ((c.x - view.x) * side) / view.w, y: oy + ((c.y - view.y) * side) / view.w }; };
    const corner = scr({ x: hb[0] + hb[2], y: hb[1] }), mid = scr({ x: hb[0] + hb[2] / 2, y: hb[1] + hb[3] / 2 });
    const d = Math.hypot(corner.x - mid.x, corner.y - mid.y) || 1;
    const x = corner.x + ((corner.x - mid.x) / d) * 30, y = corner.y + ((corner.y - mid.y) / d) * 30;
    const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
    return { x: clamp(x, 26, svgBox.w - 26), y: clamp(y, 26, svgBox.h - 26), corner };
  });
  const zoom = $derived(CANVAS / view.w);
  const unitsPerPx = $derived(view.w / stagePx);
  function resetView() { view = { x: 0, y: 0, w: CANVAS }; }
  function zoomBy(k: number) {
    const r = svgEl?.getBoundingClientRect();
    if (r) view = zoomAt(view, r, r.left + r.width / 2, r.top + r.height / 2, k, CANVAS);
  }
  const visibleCentre = () => ({ x: Math.min(CANVAS - 60, Math.max(60, view.x + view.w / 2)), y: Math.min(CANVAS - 60, Math.max(60, view.y + view.w / 2)) });

  function add(key: string, at?: { x: number; y: number }) {
    if (mode === 'equation') { eqPanel?.fill(key); return; }
    const it = items.get(key);
    if (!it) return;
    record();
    layers = [...layers, placeNew(it, layers, items, at ?? visibleCentre(), Math.min(320, view.w * 0.32))];
    selected = [layers.length - 1];
    const last = layers[layers.length - 1], prev = layers[layers.length - 2];
    status = prev && prev.x === last.x && prev.y === last.y ? `Added ${it.name}, lined up with ${layerName(layers.length - 2)} (drawn in the same frame).` : `Added ${it.name}. Drag to move, two fingers to size and turn.`;
    if (layout === 'wide') tab = 'layer';
    if (sheetOf === 'symbols') snapAt = 'peek';   // show the canvas again; the picker stays at hand
  }
  /** The layers a gesture acts on: the selection plus everything grouped with it. */
  const targets = () => {
    const groups = new Set(selected.map((i) => layers[i]?.group).filter(Boolean));
    return layers.map((_, i) => i).filter((i) => selected.includes(i) || (layers[i].group && groups.has(layers[i].group)));
  };

  // ---- canvas gestures
  //  one finger on a symbol: select and drag       two fingers (anywhere) with a selection: pinch to size, twist to turn
  //  the round handle on the selection: turn and size with one finger
  //  double-tap a symbol: reset its size and turn   double-tap the empty canvas: reset the view
  //  hold a symbol: actions sheet                   one finger on the empty canvas: pan; two (nothing selected): zoom the view
  type Pt = { x: number; y: number };
  const pointers = new Map<number, Pt>();
  let gesture: {
    kind: 'layer' | 'view' | 'handle' | 'corner'; at: number | null; start: Map<number, Pt>; from: Map<number, Layer>; view: View; rect: Rect;
    before: Layer[]; moved: boolean; recorded: boolean; held: boolean; centre: Pt; timer?: ReturnType<typeof setTimeout>;
  } | null = null;
  let gestureOn = $state(false);
  let lastTap: (PressPoint & { li: number | null }) | null = null;
  const rectOf = (): Rect => { const r = svgEl!.getBoundingClientRect(); return { left: r.left, top: r.top, width: r.width, height: r.height }; };
  const layerAt = (e: Event): number | null => {
    const g = (e.target as Element | null)?.closest?.('[data-li]');
    return g ? Number(g.getAttribute('data-li')) : null;
  };
  /** Screen centre of a layer's touch box (the pivot of the handle). */
  function centreOf(i: number): Pt {
    const r = svgEl?.querySelector(`[data-li="${i}"] .hit`)?.getBoundingClientRect();
    return r ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : { x: 0, y: 0 };
  }
  function rebase() {
    if (!gesture) return;
    gesture.start = new Map(pointers);
    gesture.from = new Map(targets().map((i) => [i, { ...layers[i] }]));
    gesture.view = { ...view };
    gesture.rect = rectOf();
    if ((gesture.kind === 'handle' || gesture.kind === 'corner') && selected.length) gesture.centre = centreOf(selected[0]);
  }
  function canvasDown(e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    svgEl?.setPointerCapture?.(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pointers.size === 1) {
      ftOpen = ftOpen && selected.length === 1;
      const onHandle = !!(e.target as Element | null)?.closest?.('[data-handle]') && selected.length > 0;
      const onCorner = !!(e.target as Element | null)?.closest?.('[data-corner]') && selected.length > 0;
      const li = onHandle || onCorner ? selected[0] : layerAt(e);
      if (li !== null && !onHandle && !onCorner) {
        if (multi || e.shiftKey || e.ctrlKey || e.metaKey) selected = selected.includes(li) ? selected.filter((x) => x !== li) : [...selected, li];
        else if (!selected.includes(li)) selected = [li];
      }
      // On the empty canvas the selection stays until the press ends as a plain tap: a pan or a pinch keeps it.
      gesture = { kind: onHandle ? 'handle' : onCorner ? 'corner' : li !== null ? 'layer' : 'view', at: li, start: new Map(), from: new Map(), view, rect: rectOf(), before: layers,
                  moved: false, recorded: false, held: false, centre: { x: 0, y: 0 } };
      rebase();
      gestureOn = true;
      if (li !== null && !onHandle && !onCorner) {
        gesture.timer = setTimeout(() => {
          if (gesture && !gesture.moved && pointers.size === 1) { gesture.held = true; selected = [li]; actionFor = li; navigator.vibrate?.(12); }
        }, LONG_PRESS_MS);
      }
    } else if (gesture) {
      clearTimeout(gesture.timer);
      gesture.moved = true;
      if (selected.length) gesture.kind = 'layer';   // two fingers with a selection: size and turn it, wherever they land
      rebase();
    }
  }
  function canvasMove(e: PointerEvent) {
    if (!pointers.has(e.pointerId) || !gesture) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const g = gesture;
    const p0 = g.start.get(e.pointerId);
    if (!g.moved && p0 && Math.hypot(e.clientX - p0.x, e.clientY - p0.y) > DRIFT_PX) { g.moved = true; clearTimeout(g.timer); }
    if (!g.moved || g.held) return;
    const ids = [...g.start.keys()].filter((k) => pointers.has(k));
    if (g.kind === 'view') {
      if (ids.length >= 2) view = pinchView(g.view, g.rect, g.start.get(ids[0])!, g.start.get(ids[1])!, pointers.get(ids[0])!, pointers.get(ids[1])!, CANVAS);
      else if (ids.length === 1 && g.view.w < CANVAS) view = panView(g.view, g.rect, g.start.get(ids[0])!, pointers.get(ids[0])!, CANVAS);
      return;
    }
    if (!g.from.size) return;
    if (!g.recorded) { history.push(g.before); g.recorded = true; histTick++; }
    const c = (p: Pt) => toCanvasPt(g.view, g.rect, p.x, p.y);
    const next = [...layers];
    if (g.kind === 'handle' && ids.length === 1) {   // the handle: turn and size about the mark's centre
      const { k, deg } = handleDelta(g.centre, g.start.get(ids[0])!, pointers.get(ids[0])!);
      for (const [i, l] of g.from) {
        const n = { ...l, scale: Math.min(MAX_SCALE, Math.max(0.05, l.scale * k)), rotation: Math.round(l.rotation + deg) };
        const it = items.get(l.symbol);
        next[i] = it ? keepPivot(l, n, it) : n;
      }
    } else if (g.kind === 'corner' && ids.length === 1) {   // corner handle: pure desktop resize without rotation
      const { k } = handleDelta(g.centre, g.start.get(ids[0])!, pointers.get(ids[0])!);
      for (const [i, l] of g.from) {
        const n = { ...l, scale: Math.min(MAX_SCALE, Math.max(0.05, l.scale * k)) };
        const it = items.get(l.symbol);
        next[i] = it ? keepPivot(l, n, it) : n;
      }
    } else if (ids.length >= 2) {     // two fingers: size and turn about the marks, follow the fingers' midpoint
      const [a0, b0] = ids.map((k) => c(g.start.get(k)!)), [a1, b1] = ids.map((k) => c(pointers.get(k)!));
      const s = Math.hypot(b1.x - a1.x, b1.y - a1.y) / Math.max(1, Math.hypot(b0.x - a0.x, b0.y - a0.y));
      const r = (Math.atan2(b1.y - a1.y, b1.x - a1.x) - Math.atan2(b0.y - a0.y, b0.x - a0.x)) * 180 / Math.PI;
      const m0 = { x: (a0.x + b0.x) / 2, y: (a0.y + b0.y) / 2 }, m1 = { x: (a1.x + b1.x) / 2, y: (a1.y + b1.y) / 2 };
      const cos = Math.cos(r * Math.PI / 180), sin = Math.sin(r * Math.PI / 180);
      for (const [i, l] of g.from) {
        const k = Math.min(MAX_SCALE, Math.max(0.05, l.scale * s)) / l.scale;
        const turned = { ...l, scale: l.scale * k, rotation: Math.round(l.rotation + r) };
        const it = items.get(l.symbol);
        if (g.from.size === 1 && it) { next[i] = keepPivot(l, turned, it, { x: m1.x - m0.x, y: m1.y - m0.y }); continue; }
        const dx = l.x - m0.x, dy = l.y - m0.y;   // a group turns about the fingers
        next[i] = { ...turned, x: m1.x + k * (dx * cos - dy * sin), y: m1.y + k * (dx * sin + dy * cos) };
      }
    } else if (ids.length === 1) {
      const a = c(g.start.get(ids[0])!), b = c(pointers.get(ids[0])!);
      for (const [i, l] of g.from) next[i] = { ...l, x: l.x + b.x - a.x, y: l.y + b.y - a.y };
    }
    layers = next;
  }
  function canvasUp(e: PointerEvent) {
    pointers.delete(e.pointerId);
    if (!gesture) return;
    if (pointers.size) { rebase(); return; }   // a finger lifted: the other carries on
    clearTimeout(gesture.timer);
    if (gesture.held) quietUntil = performance.now() + 450;   // the lifting finger must not "tap" the sheet's backdrop
    if (!gesture.moved && !gesture.held && e.type === 'pointerup' && gesture.kind !== 'handle' && gesture.kind !== 'corner') {   // a plain tap
      const now = { x: e.clientX, y: e.clientY, t: performance.now(), li: gesture.at };
      if (isDoubleTap(lastTap, now) && lastTap!.li === now.li) {
        lastTap = null;
        if (now.li !== null) resetLayer(now.li); else resetView();
      } else {
        lastTap = now;
        if (now.li === null && !multi) selected = [];
      }
    }
    if (gesture.kind === 'layer' && gesture.recorded && selected.length === 1) {   // snap the moved part onto a neighbour's anchor
      const d = snap(layers, selected[0], items);
      if (d) { const ids = targets(); layers = layers.map((l, i) => (ids.includes(i) ? { ...l, x: l.x + d.dx, y: l.y + d.dy } : l)); status = 'Snapped to an anchor.'; }
    }
    gesture = null; gestureOn = false; histTick++;
  }
  /** Double-tap: back to the size it was added at, upright and unflipped (about its own centre). */
  function resetLayer(i: number) {
    const l = layers[i], it = items.get(l?.symbol);
    if (!l) return;
    record();
    const scale = it ? placeNew(it, [], items, { x: l.x, y: l.y }, 320).scale : 1;
    const n = { ...l, scale, rotation: 0, flip_x: false, flip_y: false };
    layers = layers.map((x, j) => (j === i ? (it ? keepPivot(l, n, it) : n) : x));
    selected = [i];
    status = 'Reset size and turn.';
  }
  function contextMenu(e: MouseEvent) {   // right-click on a symbol: the same actions as a long-press
    const li = layerAt(e);
    if (li === null) return;
    e.preventDefault();
    selected = [li]; actionFor = li;
  }

  // ---- layer edits
  let actionFor = $state<number | null>(null);
  let quietUntil = 0;
  const closeActions = () => { if (performance.now() > quietUntil) actionFor = null; };
  function setSel(patch: Partial<Layer>) { record(); layers = layers.map((l, i) => (selected.includes(i) ? { ...l, ...patch } : l)); }
  function nudge(f: (l: Layer) => Partial<Layer>) { record(); layers = layers.map((l, i) => (selected.includes(i) ? { ...l, ...f(l) } : l)); }
  /** Scale or turn the selection about each mark's own centre (steppers, sliders). */
  function pivot(f: (l: Layer) => Partial<Layer>, rec = true) {
    if (rec) record();
    layers = layers.map((l, i) => {
      if (!selected.includes(i)) return l;
      const it = items.get(l.symbol), n = { ...l, ...f(l) };
      return it ? keepPivot(l, n, it) : n;
    });
  }
  const clampScale = (s: number) => Math.min(MAX_SCALE, Math.max(0.05, Math.round(s * 100) / 100));
  function remove() { record(); layers = layers.filter((_, i) => !selected.includes(i)); selected = []; actionFor = null; }
  function duplicate() { record(); const copies = selected.map((i) => ({ ...layers[i], x: layers[i].x + 20, y: layers[i].y + 20, group: null })); layers = [...layers, ...copies]; selected = copies.map((_, j) => layers.length - copies.length + j); }
  function move(dir: 'up' | 'down' | 'top' | 'bottom') {
    if (!one) return;
    record();
    const i = selected[0], l = layers[i], rest = layers.filter((_, j) => j !== i);
    const to = dir === 'top' ? rest.length : dir === 'bottom' ? 0 : dir === 'up' ? Math.min(rest.length, i + 1) : Math.max(0, i - 1);
    rest.splice(to, 0, l);
    layers = rest; selected = [to];
    if (actionFor !== null) actionFor = to;
  }
  function group() { const g = `g${Date.now().toString(36)}`; setSel({ group: g }); status = `Grouped ${selected.length} layers.`; }
  function ungroup() { setSel({ group: null }); status = 'Ungrouped.'; }

  // ---- file
  async function save(asNew = false, quiet = false) {
    error = null;
    if (!name.trim()) {
      if (quiet) return;
      error = 'Give the composition a name first.'; openSheet('file', 'full');
      setTimeout(() => nameEl?.focus(), 50);
      return;
    }
    const key = !asNew && canvasKey ? canvasKey : slugKey(name, comps.map((c) => c.key));
    const snap0 = snapshot();
    saving = true;
    try {
      const r = await api.putComposition(m, key, comp());
      lastSaved = snap0; saveFailed = false;
      if (!quiet) status = `Saved "${name}" (version ${r.version}).`;
      await loadComps();
      if (key !== canvasKey) { store.del(draftKey); onOpen(key); }
    } catch (e) {
      saveFailed = true;
      if (!quiet) error = navigator.onLine === false ? 'Offline: kept on this device; it saves when you are back.' : errText(e);
    } finally { saving = false; }
  }
  async function saveAsSymbol() {
    error = null;
    if (!layers.length) return;
    const nm = name.trim() || 'my symbol';
    try {
      if (!sets.some((s) => s.id === 'user')) await api.putSymbolSet(m, 'user', { name: 'My symbols', description: 'Saved from the Symbol Lab.', order: 99 });
      const id = slugKey(nm, sets.find((s) => s.id === 'user')?.items.map((i) => i.id) ?? []);
      await api.putSymbol(m, 'user', id, { name: nm, svg: compositionSvg(layers, items), tags: ['lab'], source: canvasKey ? `composition:${canvasKey}` : null });
      await loadSets();
      status = `Saved as symbol "${nm}" in My symbols.`;
    } catch (e) { error = errText(e); }
  }
  function download(blob: Blob, file: string) {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob); a.download = file; a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  }
  const fileName = () => slugKey(name || 'composition');

  /** Render the current manuscript crop square (`0..CANVAS`) into an offscreen canvas & base64 data URL. */
  async function renderCropCanvas(sizePx = 1600): Promise<{ canvas: HTMLCanvasElement; dataUrl: string } | null> {
    if (!crop || !cropImg || !cropBox) return null;
    try {
      const bgImg = new Image();
      bgImg.crossOrigin = 'anonymous';
      await new Promise<void>((resolve, reject) => {
        bgImg.onload = () => resolve();
        bgImg.onerror = () => reject(new Error('Failed to load manuscript crop image'));
        bgImg.src = cropImg!.url;
      });
      const c = document.createElement('canvas');
      c.width = sizePx;
      c.height = sizePx;
      const g = c.getContext('2d')!;
      g.fillStyle = crop.mode === 'beside' ? '#000' : '#fbf7ec';
      g.fillRect(0, 0, sizePx, sizePx);
      const scale = Math.min(sizePx / Math.max(1, cropBox.w), sizePx / Math.max(1, cropBox.h));
      const drawW = cropBox.w * scale;
      const drawH = cropBox.h * scale;
      const drawX = (sizePx - drawW) / 2;
      const drawY = (sizePx - drawH) / 2;
      const dx = drawX - cropBox.x * scale;
      const dy = drawY - cropBox.y * scale;
      const dw = cropImg.w * scale;
      const dh = cropImg.h * scale;
      g.drawImage(bgImg, dx, dy, dw, dh);
      return { canvas: c, dataUrl: c.toDataURL('image/jpeg', 0.92) };
    } catch {
      return null;
    }
  }

  async function exportSvg() {
    const rendered = await renderCropCanvas(1200);
    const bg = rendered && crop ? { dataUrl: rendered.dataUrl, opacity: crop.opacity, mode: crop.mode } : null;
    const svg = compositionSvg(layers, items, 20, bg);
    download(new Blob([svg], { type: 'image/svg+xml' }), `${fileName()}.svg`);
  }

  async function exportPng() {
    const sizePx = 1600;
    const rendered = await renderCropCanvas(sizePx);
    if (rendered && crop) {
      // Composite manuscript crop background + symbol layers in the exact 0..CANVAS (or side-by-side 2*CANVAS) frame
      const isBeside = crop.mode === 'beside';
      const out = document.createElement('canvas');
      out.width = isBeside ? sizePx * 2 : sizePx;
      out.height = sizePx;
      const g = out.getContext('2d')!;
      g.fillStyle = '#fbf7ec';
      g.fillRect(0, 0, out.width, out.height);
      if (isBeside) {
        g.drawImage(rendered.canvas, 0, 0, sizePx, sizePx);
      } else {
        g.save();
        g.globalAlpha = crop.opacity;
        g.drawImage(rendered.canvas, 0, 0, sizePx, sizePx);
        g.restore();
      }
      if (layers.some((l) => !l.hidden && items.has(l.symbol))) {
        // Render only the symbol layers in the 0..CANVAS frame (transparent background) on top
        const shown = layers.filter((l) => !l.hidden && items.has(l.symbol));
        const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
        const body = shown.map((l, i) => {
          const it = items.get(l.symbol)!;
          const safe = safeCanvasSvg(it);
          const s = baseSize(safe);
          const imgTag = `<image href="${esc(svgUrl(safe))}" x="${-s.w / 2}" y="${-s.h / 2}" width="${s.w}" height="${s.h}"/>`;
          const inner = l.color
            ? `<mask id="c${i}" mask-type="alpha" style="mask-type:alpha">${imgTag}</mask><rect x="${-s.w / 2}" y="${-s.h / 2}" width="${s.w}" height="${s.h}" fill="${esc(l.color)}" mask="url(#c${i})"/>`
            : imgTag;
          return `<g transform="${transform(l)}" opacity="${l.opacity}">${inner}</g>`;
        });
        const layersSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${CANVAS} ${CANVAS}" width="${sizePx}" height="${sizePx}">${body.join('')}</svg>`;
        const fgImg = new Image();
        await new Promise<void>((resolve) => {
          fgImg.onload = () => resolve();
          fgImg.onerror = () => resolve();
          fgImg.src = svgUrl(layersSvg);
        });
        g.drawImage(fgImg, isBeside ? sizePx : 0, 0, sizePx, sizePx);
      }
      out.toBlob((b) => b && download(b, `${fileName()}.png`), 'image/png');
      return;
    }
    const svg = compositionSvg(layers, items);
    const img = new Image();
    img.onload = () => {
      const k = 1600 / Math.max(img.width, img.height, 1);
      const c = document.createElement('canvas');
      c.width = Math.max(1, Math.round(img.width * k)); c.height = Math.max(1, Math.round(img.height * k));
      const g = c.getContext('2d')!;
      g.fillStyle = '#fbf7ec'; g.fillRect(0, 0, c.width, c.height);
      g.drawImage(img, 0, 0, c.width, c.height);
      c.toBlob((b) => b && download(b, `${fileName()}.png`), 'image/png');
    };
    img.src = svgUrl(svg);
  }
  async function ask() {
    if (!canvasKey) { await save(); }
    if (canvasKey || name.trim()) onAsk(canvasKey ?? slugKey(name, []));
  }
  function newComp() { store.del(draftKey); onOpen(null); if (!canvasKey) openComp(null); }

  async function applyModifiedSymbolSvg(newSvg: string, labelSuffix: string) {
    if (!one || selected.length !== 1) return;
    const idx = selected[0], l = layers[idx];
    const it = items.get(l.symbol);
    if (!it) return;
    const oldInk = inkLocal(it);
    const oldSpan = Math.max(oldInk[2], oldInk[3], 1) * l.scale;
    const baseName = it.name.replace(/\s*\((norm|crop|grown|repaired)\)$/i, '');
    const nm = `${baseName} (${labelSuffix})`;
    const userSet = sets.find((s) => s.id === 'user');
    const id = slugKey(nm, userSet?.items.map((x) => x.id) ?? []);
    const key = `user:${id}`;
    const bb = inkBBox(newSvg);
    const newIt: SymbolItem = {
      id, key, name: nm, svg: newSvg, anchors: it.anchors ?? [], tags: [...new Set([...(it.tags ?? []), 'lab', labelSuffix])],
      source: it.source ?? `symbol:${it.key}`, bbox: bb, provenance: it.provenance ?? null,
    };
    if (userSet) {
      sets = sets.map((s) => (s.id === 'user' ? { ...s, items: [...s.items.filter((x) => x.key !== key), newIt] } : s));
    } else {
      sets = [...sets, { id: 'user', name: 'My symbols', description: 'Saved from the Symbol Lab.', items: [newIt] }];
    }
    const newInk = inkLocal(newIt);
    const newSpan = Math.max(newInk[2], newInk[3], 1);
    const nextScale = clampScale(oldSpan / newSpan);
    record();
    const updated = { ...l, symbol: key, scale: nextScale };
    layers = layers.map((x, j) => (j === idx ? keepPivot(l, updated, newIt) : x));
    status = `Updated symbol "${nm}".`;
    try {
      if (!userSet) await api.putSymbolSet(m, 'user', { name: 'My symbols', description: 'Saved from the Symbol Lab.', order: 99 });
      await api.putSymbol(m, 'user', id, { name: nm, svg: newSvg, tags: newIt.tags, source: newIt.source, ...(bb ? { bbox: bb } : {}) } as any);
    } catch { /* kept in local state even if offline or guest */ }
  }

  function normalizeSelectedCrop(margin = 0.12, label = 'norm') {
    if (!one) return;
    const it = items.get(one.symbol);
    if (!it) return;
    const { svg } = normalizeSymbolSvg(it.svg, margin);
    applyModifiedSymbolSvg(svg, label);
    actionFor = null;
  }

  function growSelectedFrame(factor = 0.25) {
    if (!one) return;
    const it = items.get(one.symbol);
    if (!it) return;
    const svg = padSymbolFrame(it.svg, factor);
    applyModifiedSymbolSvg(svg, factor > 0 ? 'grown' : 'crop');
    actionFor = null;
  }

  function loadPageUnderCanvas(pg?: string) {
    const target = pg || folioTarget || crop?.page || pages[0]?.page || 'f1r';
    if (!target) return;
    folioTarget = target;
    crop = { page: target, x: 0, y: 0, w: 1, h: 1, opacity: 1, mode: 'under' };
    status = `Loaded page ${target} under the canvas.`;
  }

  function sendSymbolToFolio(pg?: string) {
    const target = pg || folioTarget || crop?.page || pages[0]?.page || 'f1r';
    let svg = '';
    let symName = 'Symbol overlay';
    if (one && items.get(one.symbol)) {
      const it = items.get(one.symbol)!;
      svg = normalizeSymbolSvg(it.svg, 0.12).svg;
      symName = it.name;
    } else if (layers.length) {
      svg = compositionSvg(layers, items);
      symName = name.trim() || 'Composition';
    }
    if (!svg) { error = 'Pick or add a symbol first to draw over a page.'; return; }
    try {
      sessionStorage.setItem('ws-page-symbol-overlay', JSON.stringify({ m, page: target, svg, name: symName }));
    } catch { /* no storage */ }
    onDrawOnPage(target);
  }

  const dragStart = (e: DragEvent, key: string) => { e.dataTransfer?.setData('application/x-ws-symbol', key); if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy'; };
  const cropBox = $derived(cropImg && crop ? { x: crop.x * cropImg.w, y: crop.y * cropImg.h, w: crop.w * cropImg.w, h: crop.h * cropImg.h } : null);
  const size = (l: Layer) => { const it = items.get(l.symbol); return it ? baseSize(safeCanvasSvg(it)) : { w: 200, h: 200 }; };
  /** Touch box of a layer: its ink, at least 44 screen px across. */
  function hitBox(l: Layer): [number, number, number, number] {
    const it = items.get(l.symbol);
    const [x, y, w, h] = it ? inkLocal(it) : [-100, -100, 200, 200];
    const min = (44 * unitsPerPx) / Math.max(0.05, l.scale);
    const W = Math.max(w, min), H = Math.max(h, min);
    return [x + w / 2 - W / 2, y + h / 2 - H / 2, W, H];
  }
  /** The colour picker needs #rrggbb; anything else shows the ink default. */
  const colourIn = (c: string | null) => (c && /^#[0-9a-fA-F]{6}$/.test(c) ? c : '#1d150b');
  const layerName = (i: number) => items.get(layers[i]?.symbol)?.name ?? layers[i]?.symbol ?? '';
</script>


{#snippet stepper(label: string, value: string, dec: () => void, inc: () => void, set: (v: number) => void, test = '')}
  <div class="stepper">
    <span class="slabel">{label}</span>
    <button type="button" aria-label={`${label} down`} onclick={dec}>−</button>
    <input type="number" inputmode="decimal" aria-label={label} data-test={test || null} {value}
           onchange={(e) => { const v = Number(e.currentTarget.value); if (Number.isFinite(v)) set(v); }}
           onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
    <button type="button" aria-label={`${label} up`} onclick={inc}>+</button>
  </div>
{/snippet}

<!-- Numbers for the one selected layer: in the fine-tune popover and in the side panel. -->
{#snippet tune()}
  {#if one}
    <div class="pair">
    {@render stepper('Scale', one.scale.toFixed(2), () => pivot((l) => ({ scale: clampScale(l.scale / 1.1) })), () => pivot((l) => ({ scale: clampScale(l.scale * 1.1) })), (v) => pivot(() => ({ scale: clampScale(v) })), 'ft-scale')}
    {@render stepper('Turn °', String(Math.round(one.rotation)), () => pivot((l) => ({ rotation: l.rotation - 1 })), () => pivot((l) => ({ rotation: l.rotation + 1 })), (v) => pivot(() => ({ rotation: Math.round(v) })), 'ft-rotation')}
    </div>
    <div class="quick">
      <button type="button" onclick={() => pivot((l) => ({ rotation: l.rotation - 15 }))}>−15°</button>
      <button type="button" onclick={() => pivot((l) => ({ rotation: l.rotation + 15 }))}>+15°</button>
      <button type="button" onclick={() => pivot((l) => ({ rotation: l.rotation + 90 }))}>90°</button>
      <button type="button" onclick={() => pivot(() => ({ rotation: 0 }))}>0°</button>
    </div>
    <div class="pair">
      {@render stepper('Opacity %', String(Math.round(one.opacity * 100)), () => setSel({ opacity: Math.max(0.05, Math.round((one!.opacity - 0.1) * 20) / 20) }), () => setSel({ opacity: Math.min(1, Math.round((one!.opacity + 0.1) * 20) / 20) }), (v) => setSel({ opacity: Math.min(1, Math.max(0.05, v / 100)) }), 'ft-opacity')}
      <div class="stepper colour">
        <span class="slabel">Colour</span>
        <input type="color" aria-label="Colour" value={colourIn(one.color)} onchange={(e) => { if (isSafeColour(e.currentTarget.value)) setSel({ color: e.currentTarget.value }); }} />
        {#if one.color}<button type="button" class="orig" onclick={() => setSel({ color: null })}>Original</button>{/if}
      </div>
    </div>
  {/if}
{/snippet}

<!-- Everything else a selection can do: the action sheet (hold a symbol, or "More") and the side panel. -->
{#snippet actionsGrid()}
  <div class="agrid">
    {#if one}
      <button type="button" onclick={() => move('top')}>⤒ To front</button>
      <button type="button" onclick={() => move('up')}>↑ Raise</button>
      <button type="button" onclick={() => move('down')}>↓ Lower</button>
      <button type="button" onclick={() => move('bottom')}>⤓ To back</button>
    {/if}
    <button type="button" onclick={() => nudge((x) => ({ flip_x: !x.flip_x }))}>⇋ Flip ↔</button>
    <button type="button" onclick={() => nudge((x) => ({ flip_y: !x.flip_y }))}>⇵ Flip ↕</button>
    <button type="button" onclick={() => pivot((x) => ({ rotation: x.rotation + 90 }))}>⟳ Turn 90°</button>
    <button type="button" onclick={() => { duplicate(); if (actionFor !== null) actionFor = selected[0] ?? null; }}>⧉ Duplicate</button>
    <button type="button" onclick={() => { nudge((x) => ({ hidden: !x.hidden })); actionFor = null; }}>{one?.hidden ? '◉ Show' : '◌ Hide'}</button>
    {#if selected.length > 1}<button type="button" onclick={group}>⛓ Group</button>{/if}
    {#if selected.some((i) => layers[i]?.group)}<button type="button" onclick={ungroup}>Ungroup</button>{/if}
    {#if one}
      <button type="button" data-test="normalize-symbol" title="Fit crop box tightly around the symbol ink" onclick={() => normalizeSelectedCrop(0.12, 'norm')}>⌑ Normalize crop</button>
      <button type="button" data-test="crop-tight-symbol" title="Crop tightly to the symbol ink edges" onclick={() => normalizeSelectedCrop(0.02, 'crop')}>✂ Crop tight</button>
      <button type="button" data-test="grow-symbol" title="Grow frame around the symbol (+25% margin)" onclick={() => growSelectedFrame(0.25)}>⬚ Grow frame</button>
      <button type="button" data-test="place-on-folio" title="Place and draw with this symbol over any manuscript page" onclick={() => { actionFor = null; sendSymbolToFolio(); }}>📄 Draw on page</button>
    {/if}
    <button type="button" class:on={multi} aria-pressed={multi} onclick={() => (multi = !multi)}>☐ Select several</button>
    <button type="button" class="danger" onclick={remove}>✕ Delete</button>
  </div>
{/snippet}

{#snippet layerPanel()}
  <div class="panelbody">
    {#if selected.length === 0}
      <p class="muted">Tap a symbol on the canvas (or a chip under it) to select it. Drag to move; two fingers to size and turn; the round handle turns it with one finger; double-tap resets it; hold it for more. With nothing selected, pinch the canvas to zoom and drag to pan.</p>
      <button type="button" class="wbtn" class:on={multi} aria-pressed={multi} onclick={() => (multi = !multi)}>Select several</button>
    {:else}
      <p class="selname">{selected.length === 1 ? layerName(selected[0]) : `${selected.length} layers`}{one?.group ? ' · grouped' : ''}</p>
      {@render tune()}
      {@render actionsGrid()}
      <button type="button" class="wbtn" onclick={() => (selected = [])}>Deselect</button>
    {/if}
    {@render cropControls()}
  </div>
{/snippet}

{#snippet cropControls()}
  <h4>Draw over manuscript page</h4>
  <div class="quick">
    {#if pages.length}
      <select aria-label="Manuscript page" data-test="draw-on-page-select" value={folioTarget || crop?.page || pages[0]?.page || ''} onchange={(e) => (folioTarget = e.currentTarget.value)}>
        {#each pages as pg (pg.page)}<option value={pg.page}>{pg.label}</option>{/each}
      </select>
    {/if}
    <button type="button" data-test="load-page-under" onclick={() => loadPageUnderCanvas()}>Load page in Lab</button>
    <button type="button" data-test="draw-on-folio-btn" disabled={!layers.length && !one} onclick={() => sendSymbolToFolio()}>Draw on page in Viewer</button>
  </div>
  {#if crop}
    <h4>Page crop · {crop.page}</h4>
    <div class="quick">
      <label class="op">Opacity <input type="range" min="0" max="1" step="0.05" value={crop.opacity} oninput={(e) => (crop = { ...crop!, opacity: Number(e.currentTarget.value) })} aria-label="Crop opacity" /></label>
      <button type="button" onclick={() => (crop = { ...crop!, mode: crop!.mode === 'under' ? 'beside' : 'under' })}>{crop.mode === 'under' ? 'Beside' : 'Under'}</button>
    </div>
  {/if}
{/snippet}

{#snippet filePanel(inSheet: boolean)}
  <div class="panelbody">
    {#if inSheet}
      <div class="prow"><strong class="ftitle">Composition</strong><button type="button" class="ibtn" aria-label="Close" data-test="close-file" onclick={() => (sheetOf = null)}>✕</button></div>
    {/if}
    <label>Name<input bind:this={nameEl} bind:value={name} placeholder="e.g. sign from parts" data-test="name" enterkeyhint="done"
                      onfocus={() => { if (inSheet) snapAt = 'full'; }} /></label>
    <label>Notes<textarea bind:value={notes} rows="2" onfocus={() => { if (inSheet) snapAt = 'full'; }}></textarea></label>
    <div class="quick">
      <button type="button" class="primary" data-test="save-confirm" onclick={() => save()}>{canvasKey ? 'Save' : 'Save new'}</button>
      {#if canvasKey}<button type="button" onclick={() => save(true)}>Save as copy</button>{/if}
      <button type="button" onclick={saveAsSymbol} disabled={!layers.length}>Save as symbol</button>
    </div>
    <div class="quick">
      <button type="button" data-test="export-svg" onclick={exportSvg} disabled={!layers.length && !crop}>Export SVG</button>
      <button type="button" data-test="export-png" onclick={exportPng} disabled={!layers.length && !crop}>Export PNG</button>
      <button type="button" onclick={ask} disabled={!layers.length}>Ask the assistant</button>
    </div>
    {#if crop}
      {@render cropControls()}
      <p class="muted">Compared with {crop.page}. <button type="button" class="link" onclick={() => (crop = null)}>Remove crop</button></p>
    {:else}
      <p class="muted">To compare with the manuscript: on a page, open Aa and press "Crop to Symbol Lab", then drag a box.</p>
    {/if}
    <h4>Saved compositions</h4>
    <ul class="comps">
      <li><button type="button" onclick={newComp}>+ New, empty</button></li>
      {#each comps as c (c.key)}<li><button type="button" class:on={c.key === canvasKey} onclick={() => { sheetOf = null; onOpen(c.key); }}>{c.name}</button></li>{/each}
    </ul>
  </div>
{/snippet}

<div class="lab {layout}" class:short={box.h < 480} class:eqmode={mode === 'equation'} class:sheet-on={sheetOn} bind:this={root} data-layout={layout} data-zoom={zoom.toFixed(3)} data-layers={JSON.stringify(layers)}
     style:--sheet-h={sheetOn ? `${sheetPx}px` : '0px'}>
  {#if layout === 'wide'}
    <aside class="palette"><SymbolBrowser {m} {sets} loading={setsLoading} error={setsError} onRetry={loadSets} onPick={add} inSheet={false} pickHint={mode === 'equation' ? 'Tap or press Enter to fill slot' : 'Matching symbols · ↑↓ + Enter to add'} onClose={() => (sheetOf = null)} /></aside>
  {/if}

  <section class="stagewrap">
    <div class="toolbar">
      <div class="seg" role="radiogroup" aria-label="Lab mode">
        <button type="button" role="radio" aria-checked={mode === 'canvas'} class:on={mode === 'canvas'} onclick={() => { mode = 'canvas'; if (eqKey) onOpen(null); }}>Canvas</button>
        <button type="button" role="radio" aria-checked={mode === 'equation'} class:on={mode === 'equation'} onclick={() => { mode = 'equation'; }}>A + B = C</button>
      </div>
      {#if mode === 'canvas'}
        <button type="button" class="ico" onclick={undo} disabled={!(histTick >= 0 && history.canUndo)} title="Undo (Ctrl+Z)" aria-label="Undo">↶</button>
        <button type="button" class="ico" onclick={redo} disabled={!(histTick >= 0 && history.canRedo)} title="Redo (Ctrl+Y)" aria-label="Redo">↷</button>
        {#if one}
          <button type="button" data-test="toolbar-normalize" title="Normalize symbol crop box to ink" onclick={() => normalizeSelectedCrop(0.12, 'norm')}>⌑ Fit crop</button>
        {/if}
        {#if layers.length || one}
          <button type="button" data-test="toolbar-draw-on-page" title="Overlay and draw with this symbol over any manuscript page" onclick={() => sendSymbolToFolio()}>📄 Draw on page</button>
        {/if}
        <span class="sep"></span>
        <span class="verbadge" data-test="lab-version" title="Symbol Lab build and glyph set version">Symbol Lab {appVersion}</span>
        {#if layout === 'sheet'}<button type="button" class:on={sheetOf === 'file'} data-test="open-file" aria-label="Name, notes, export and saved compositions" onclick={() => (sheetOf === 'file' ? (sheetOf = null) : openSheet('file', 'half'))}>File</button>{/if}
        <button type="button" class="save" data-test="save" onclick={() => save()} title="Save the composition">Save</button>
      {:else}
        <span class="sep"></span>
        <span class="verbadge" data-test="lab-version" title="Symbol Lab build and glyph set version">Symbol Lab {appVersion}</span>
        {#if layout === 'sheet'}<button type="button" data-test="open-picker" class:on={sheetOf === 'symbols'} onclick={() => (sheetOf === 'symbols' ? (sheetOf = null) : openSheet('symbols', 'half'))}>Symbols</button>{/if}
      {/if}
    </div>
    {#if setsError}
      <div class="errbar" role="alert" data-test="sets-error">
        <span>Couldn't load symbols: {setsError}</span>
        <button type="button" onclick={loadSets} disabled={setsLoading}>{setsLoading ? 'Retrying…' : 'Retry'}</button>
      </div>
    {/if}
    {#if mode === 'equation'}
      <div class="eqwrap">
        <EquationPanel bind:this={eqPanel} {m} {sets} {items} {thumbs} {years} {crop} comps={compsFull} onAsk={onAskEquation}
                       narrow={layout === 'sheet'} short={layout !== 'sheet' && box.h < 560} onPickSlot={() => { if (layout === 'sheet' && sheetOf !== 'symbols') openSheet('symbols', 'half'); }}
                       {eqKey} onOpenEq={(k) => onOpen(k ? `eq:${k}` : null)} />
      </div>
    {:else}
      <div class="stages">
        {#if crop?.mode === 'beside' && cropImg && cropBox}
          <svg class="cropside" viewBox={`${cropBox.x} ${cropBox.y} ${cropBox.w} ${cropBox.h}`} aria-label={`Crop of ${crop.page}`}>
            <image href={cropImg.url} width={cropImg.w} height={cropImg.h} />
          </svg>
        {/if}
        <div class="canvaswrap">
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <svg class="canvas" bind:this={svgEl} viewBox={`${view.x} ${view.y} ${view.w} ${view.w}`} role="application" aria-label="Symbol Lab canvas"
               onpointerdown={canvasDown} onpointermove={canvasMove} onpointerup={canvasUp} onpointercancel={canvasUp} oncontextmenu={contextMenu}
               ondragover={(e) => { if (e.dataTransfer?.types.includes('application/x-ws-symbol')) e.preventDefault(); }}
               ondrop={(e) => { const k = e.dataTransfer?.getData('application/x-ws-symbol'); if (k && svgEl) { e.preventDefault(); add(k, toCanvasPt(view, svgEl.getBoundingClientRect(), e.clientX, e.clientY)); } }}>
            <rect width={CANVAS} height={CANVAS} class="paper" />
            {#if crop?.mode === 'under' && cropImg && cropBox}
              <svg x="0" y="0" width={CANVAS} height={CANVAS} viewBox={`${cropBox.x} ${cropBox.y} ${cropBox.w} ${cropBox.h}`} opacity={crop.opacity} pointer-events="none">
                <image href={cropImg.url} width={cropImg.w} height={cropImg.h} />
              </svg>
            {/if}
            {#each layers as l, i (i)}
              {#if !l.hidden && items.get(l.symbol)}
                {@const s = size(l)}
                {@const hb = hitBox(l)}
                <g transform={transform(l)} opacity={l.opacity} class="layer" class:sel={selected.includes(i)} data-li={i}>
                  {#if l.color && isSafeColour(l.color)}
                    <mask id={`lab-m${i}`} style="mask-type:alpha"><image href={urls.get(l.symbol)} x={-s.w / 2} y={-s.h / 2} width={s.w} height={s.h} /></mask>
                    <rect x={-s.w / 2} y={-s.h / 2} width={s.w} height={s.h} fill={l.color} mask={`url(#lab-m${i})`} />
                  {:else}
                    <image href={urls.get(l.symbol)} x={-s.w / 2} y={-s.h / 2} width={s.w} height={s.h} />
                  {/if}
                  <rect class="hit" x={hb[0]} y={hb[1]} width={hb[2]} height={hb[3]} />
                  {#if selected.includes(i)}
                    <rect class="halo" x={hb[0]} y={hb[1]} width={hb[2]} height={hb[3]} />
                    <rect class="outline" x={hb[0]} y={hb[1]} width={hb[2]} height={hb[3]} />
                    {#each [[0, 0], [1, 0], [0, 1], [1, 1]] as [fx, fy]}
                      <circle class="handle" data-corner="1" data-test="corner-handle" cx={hb[0] + fx * hb[2]} cy={hb[1] + fy * hb[3]} r={(7 * unitsPerPx) / l.scale} />
                    {/each}
                    {#each items.get(l.symbol)!.anchors as a}<circle class="anchor" cx={(a.x - 0.5) * s.w} cy={(a.y - 0.5) * s.h} r={(5 * unitsPerPx) / l.scale} />{/each}
                  {/if}
                </g>
              {/if}
            {/each}
          </svg>
          {#if handleAt}
            <!-- the turn-and-size handle: one finger turns and sizes the selection about its centre (48 px target, always on screen) -->
            <svg class="stem" aria-hidden="true"><line x1={handleAt.corner.x} y1={handleAt.corner.y} x2={handleAt.x} y2={handleAt.y} /></svg>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="rh" data-handle="1" data-test="rot-handle" title="Drag to turn and size" style:left={`${handleAt.x}px`} style:top={`${handleAt.y}px`}
                 onpointerdown={canvasDown} onpointermove={canvasMove} onpointerup={canvasUp} onpointercancel={canvasUp}><span>↻</span></div>
          {/if}
          {#if !layers.length && !sheetOn && crop?.mode === 'under'}
            <p class="pagetip" data-test="page-tip">Page {crop.page} under the canvas. {layout === 'wide' ? 'Tap or drag a symbol on the left onto it.' : 'Pick a symbol to place on it.'}</p>
          {:else if !layers.length && !sheetOn}
            <div class="empty">
              <p>Empty canvas</p>
              {#if layout !== 'wide'}<button type="button" data-test="open-browser" onclick={() => openSheet('symbols', 'half')}>Pick a symbol</button>
              {:else}<p class="muted">Tap a symbol on the left, or drag it here.</p>{/if}
            </div>
          {/if}
          <div class="zoombar" aria-label="Canvas view">
            <button type="button" aria-label="Zoom out" onclick={() => zoomBy(1 / 1.25)}>−</button>
            <button type="button" class="pct" data-test="reset-view" aria-label="Reset view" title="Reset view (Ctrl+0, or double-tap the empty canvas)" onclick={resetView}>{Math.round(zoom * 100)}%</button>
            <button type="button" aria-label="Zoom in" onclick={() => zoomBy(1.25)}>+</button>
          </div>
          {#if saveState}<span class="savestate {saveState.cls}" data-test="save-state" role="status">{saveState.text}</span>{/if}
          {#if status}<p class="toast" role="status">{status}</p>{/if}
          {#if error}<p class="error" role="alert">{error} <button type="button" class="link" onclick={() => (error = null)}>dismiss</button></p>{/if}

          {#if ftOpen && one && layout === 'sheet'}
            <div class="pop" role="dialog" aria-label={`Fine-tune ${layerName(selected[0])}`} data-test="fine-tune-pop">
              <div class="pophead"><b>{layerName(selected[0])}</b><button type="button" class="ibtn" aria-label="Close fine-tune" data-test="fine-tune-close" onclick={() => (ftOpen = false)}>✕</button></div>
              {@render tune()}
            </div>
          {/if}

          {#if !sheetOn}
            <div class="cbar">
              {#if layers.length}
                <div class="chips layerchips" role="listbox" aria-label="Layers, top first" aria-multiselectable={multi}>
                  {#each [...layers.keys()].reverse() as i (i)}
                    <button type="button" role="option" class="lchip" aria-selected={selected.includes(i)} class:on={selected.includes(i)} class:hid={layers[i].hidden}
                            onclick={() => (selected = multi ? (selected.includes(i) ? selected.filter((x) => x !== i) : [...selected, i]) : [i])}>
                      {#if items.get(layers[i].symbol)}<img src={thumbs.get(layers[i].symbol)} alt="" width="28" height="28" />{/if}
                      <span>{layerName(i)}{layers[i].group ? ' ⛓' : ''}</span></button>
                  {/each}
                </div>
              {/if}
              <div class="acts">
                {#if layout === 'sheet'}<button type="button" class="primary" data-test="open-picker" onclick={() => openSheet('symbols', 'half')}>＋ Symbol</button>{/if}
                {#if selected.length}
                  {#if one}<button type="button" class:on={layout === 'sheet' ? ftOpen : tab === 'layer'} aria-expanded={layout === 'sheet' ? ftOpen : undefined} data-test="fine-tune"
                                   onclick={() => { if (layout === 'sheet') ftOpen = !ftOpen; else tab = 'layer'; }}>Adjust</button>{/if}
                  <button type="button" onclick={() => nudge((x) => ({ flip_x: !x.flip_x }))} aria-label="Flip left to right">⇋</button>
                  <button type="button" data-test="more" onclick={() => { ftOpen = false; actionFor = selected[0]; }}>More</button>
                  <button type="button" class="ibtn" aria-label="Deselect" data-test="deselect" onclick={() => (selected = [])}>✕</button>
                {:else if layout === 'sheet'}
                  <button type="button" class:on={multi} aria-pressed={multi} onclick={() => (multi = !multi)}>{multi ? 'Several: on' : 'Select several'}</button>
                {/if}
              </div>
            </div>
          {/if}
        </div>
      </div>
    {/if}
  </section>

  {#if layout !== 'sheet' && !(layout === 'wide' && mode === 'equation')}
    <aside class="panel">
      <div class="tabs" role="tablist">
        {#if layout === 'side'}<button type="button" role="tab" aria-selected={tab === 'symbols'} class:on={tab === 'symbols'} onclick={() => showTab('symbols')}>Symbols</button>{/if}
        {#if mode === 'canvas'}
          <button type="button" role="tab" aria-selected={tab === 'layer'} class:on={tab === 'layer'} onclick={() => showTab('layer')}>Layer{selected.length ? ` · ${selected.length === 1 ? layerName(selected[0]) : selected.length}` : ''}</button>
          <button type="button" role="tab" aria-selected={tab === 'file'} class:on={tab === 'file'} onclick={() => showTab('file')}>File</button>
        {/if}
      </div>
      {#if tab === 'symbols' && layout === 'side'}<SymbolBrowser {m} {sets} loading={setsLoading} error={setsError} onRetry={loadSets} onPick={add} inSheet={false} pickHint={mode === 'equation' ? 'Tap or press Enter to fill slot' : 'Matching symbols · ↑↓ + Enter to add'} onClose={() => (sheetOf = null)} />
      {:else if tab === 'layer'}<div class="scroll">{@render layerPanel()}</div>
      {:else if tab === 'file'}<div class="scroll">{@render filePanel(false)}</div>{/if}
    </aside>
  {/if}

  {#if sheetOn}
    <!-- the bottom sheet: over the canvas (which shrinks to the space above it), never pushing the page -->
    <aside class="psheet" class:dragging={!!sheetDrag} style:height={`${sheetPx}px`} aria-label={sheetOf === 'file' ? 'Composition' : 'Symbol picker'} data-test="sheet" data-snap={snapAt}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="grab" onpointerdown={grabDown} onpointermove={grabMove} onpointerup={grabUp} onpointercancel={grabUp}
           title="Drag to resize; tap to step" aria-label="Resize the sheet"><span></span></div>
      {#if sheetOf === 'symbols'}<SymbolBrowser {m} {sets} loading={setsLoading} error={setsError} onRetry={loadSets} onPick={add} inSheet={true} pickHint={mode === 'equation' ? 'Tap or press Enter to fill slot' : 'Matching symbols · ↑↓ + Enter to add'} onClose={() => (sheetOf = null)} onSearchFocus={() => (snapAt = 'full')} />
      {:else}<div class="scroll">{@render filePanel(true)}</div>{/if}
    </aside>
  {/if}

  {#if actionFor !== null && layers[actionFor]}
    {@const l = layers[actionFor]}
    <button type="button" class="scrim" aria-label="Close actions" onclick={closeActions}></button>
    <div class="actions" role="dialog" aria-label={`Actions for ${layerName(actionFor)}`} data-test="action-sheet">
      <div class="ahead">
        {#if items.get(l.symbol)}<img src={thumbs.get(l.symbol)} alt="" width="40" height="40" />{/if}
        <b>{selected.length > 1 ? `${selected.length} layers` : layerName(actionFor)}</b>
        <button type="button" class="primary" onclick={() => (actionFor = null)}>Done</button>
      </div>
      {@render actionsGrid()}
      {@render stepper('Opacity %', String(Math.round(l.opacity * 100)), () => setSel({ opacity: Math.max(0.05, Math.round((l.opacity - 0.1) * 20) / 20) }), () => setSel({ opacity: Math.min(1, Math.round((l.opacity + 0.1) * 20) / 20) }), (v) => setSel({ opacity: Math.min(1, Math.max(0.05, v / 100)) }))}
    </div>
  {/if}
</div>

<style>
  /* Colours: the app's tokens (dark), with a light set when the device asks for it. */
  .lab {
    --paper: #fbf7ec; --outside: #15120e; --sel: #2f8fe0; --ok: #9be3b4; --warn: #ffd58a; --err-bg: #4a1d17; --err: #ffd6cf; --on-accent: #17120b;
    --danger: #ffb4a8; --float: rgba(26, 22, 18, 0.92); --float-text: #f1e9da;
    --safe-b: env(safe-area-inset-bottom, 0px);
    height: 100%; min-height: 0; min-width: 0; max-width: 100%; box-sizing: border-box; position: relative; overflow: hidden;
    display: grid; background: var(--bg); color: var(--text); overscroll-behavior: none;
    padding-left: env(safe-area-inset-left); padding-right: env(safe-area-inset-right);
  }
  @media (prefers-color-scheme: light) {
    .lab {
      --bg: #f3eee4; --panel: #fffdf8; --panel-2: #ece4d6; --line: #cfc2ab; --text: #1d150b; --muted: #5e5140;
      --accent: #d2952a; --focus: #0b63b6; --outside: #ddd4c4; --sel: #0b63b6; --ok: #17663a; --warn: #7a4a00; --err-bg: #fde2dc; --err: #7a1d10;
      --danger: #a3271a; color-scheme: light;
    }
  }
  .lab.sheet { grid-template-rows: minmax(0, 1fr); grid-template-columns: minmax(0, 1fr); }
  .lab.side { grid-template-columns: minmax(0, 1fr) clamp(280px, 38%, 400px); grid-template-rows: minmax(0, 1fr); }
  .lab.side.short { grid-template-columns: minmax(0, 1fr) clamp(260px, 34%, 340px); }
  /* beside a panel the chips and the actions share one row under the canvas */
  .lab:not(.sheet) .cbar { grid-template-columns: minmax(0, 1fr) auto; align-items: end; }
  .lab:not(.sheet) { --cbar-h: 64px; }
  .lab.short .toolbar { padding: 4px 8px; }
  .lab.wide { grid-template-columns: clamp(230px, 21%, 320px) minmax(0, 1fr) clamp(250px, 23%, 340px); grid-template-rows: minmax(0, 1fr); }
  .lab.wide.eqmode { grid-template-columns: clamp(230px, 23%, 340px) minmax(0, 1fr); }

  /* ---- canvas side */
  .stagewrap { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; }
  .toolbar { display: flex; gap: 5px; padding: 6px 8px; align-items: center; flex-wrap: wrap; border-bottom: 1px solid var(--line); background: var(--panel); flex: none; min-width: 0; box-sizing: border-box; }
  .seg { display: flex; gap: 0; border: 1px solid var(--line); border-radius: 12px; overflow: hidden; flex: none; }
  .seg button { border: 0 !important; border-radius: 0 !important; padding: 0 10px !important; }
  .toolbar button { min-height: 40px; min-width: 40px; padding: 0 10px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.88rem; flex: none; }
  .toolbar .ico { font-size: 1.2rem; padding: 0; width: 40px; }
  .lab.sheet .toolbar { gap: 4px; padding: 4px 6px; }
  .lab.sheet .toolbar button { min-height: 36px; min-width: 34px; padding: 0 8px; font-size: 0.82rem; }
  .lab.sheet .toolbar .ico { width: 34px; font-size: 1.1rem; }
  .lab.sheet .seg button { padding: 0 7px !important; }
  .lab.sheet .verbadge { display: none; }
  .toolbar button:disabled { opacity: 0.35; cursor: default; }
  .toolbar .save { font-weight: 700; }
  .sep { flex: 1; min-width: 0; }
  .eqwrap { flex: 1; min-height: 0; display: flex; flex-direction: column; padding-bottom: var(--sheet-h); }
  .stages { flex: 1; min-height: 0; display: flex; gap: 8px; padding: 6px; }
  .lab.sheet .stages { flex-direction: column; padding: 4px 4px 0; }
  /* With the sheet up the canvas shrinks to the space above it (the page itself never moves). */
  .lab.sheet-on .stages { padding-bottom: var(--sheet-h); }
  .canvaswrap { position: relative; flex: 1; min-width: 0; min-height: 0; overflow: hidden; border-radius: 10px; }
  .canvas, .cropside { width: 100%; height: 100%; display: block; border-radius: 10px; }
  .canvas { touch-action: none; background: var(--outside); user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
  .cropside { flex: 1; min-width: 0; min-height: 0; background: #000; }
  .paper { fill: var(--paper); }
  .layer { cursor: move; }
  .layer :global(*) { pointer-events: none; }
  .layer .hit { fill: transparent; pointer-events: all; }
  .layer .handle { pointer-events: all; cursor: nwse-resize; }
  .verbadge { font-size: 0.74rem; color: var(--muted); background: var(--panel-2); border: 1px solid var(--line); border-radius: 999px; padding: 3px 9px; white-space: nowrap; flex: none; user-select: none; }
  .halo { fill: rgba(47, 143, 224, 0.08); stroke: #fff; stroke-width: 5; vector-effect: non-scaling-stroke; }
  .outline { fill: none; stroke: var(--sel); stroke-width: 2.5; stroke-dasharray: 8 5; vector-effect: non-scaling-stroke; }
  .handle { fill: #fff; stroke: var(--sel); stroke-width: 3; vector-effect: non-scaling-stroke; }
  .anchor { fill: #e0644f; stroke: #fff; stroke-width: 1.5; vector-effect: non-scaling-stroke; }
  .stem { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; overflow: visible; }
  .stem line { stroke: var(--sel); stroke-width: 2; }
  .rh { position: absolute; width: 48px; height: 48px; margin: -24px 0 0 -24px; display: grid; place-items: center; touch-action: none; cursor: grab; z-index: 2; user-select: none; -webkit-user-select: none; }
  .rh span { width: 28px; height: 28px; border-radius: 50%; background: var(--sel); border: 2.5px solid #fff; color: #fff; font: 700 1rem/28px system-ui, sans-serif; text-align: center; box-shadow: 0 2px 8px rgba(0, 0, 0, 0.4); }
  .empty { position: absolute; inset: 0 0 120px; display: grid; place-content: center; justify-items: center; gap: 8px; pointer-events: none; color: #6e604b; }
  .empty p { margin: 0; font-size: 1rem; }
  .empty button { pointer-events: auto; min-height: 48px; padding: 0 20px; border-radius: 24px; border: 0; background: var(--accent); color: var(--on-accent); font: inherit; font-weight: 700; cursor: pointer; }
  .savestate { position: absolute; top: 8px; right: 8px; padding: 4px 10px; border-radius: 999px; font-size: 0.78rem; font-weight: 600;
               background: rgba(20, 16, 12, 0.82); color: #f1e9da; pointer-events: none; max-width: 45%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .savestate.ok { color: #9be3b4; }
  .savestate.warn { color: #ffd58a; }
  .pagetip { position: absolute; left: 50%; top: 10px; transform: translateX(-50%); margin: 0; padding: 6px 12px; border-radius: 999px; pointer-events: none;
             background: rgba(20, 16, 12, 0.82); color: #f1e9da; font-size: 0.82rem; white-space: nowrap; max-width: calc(100% - 140px); overflow: hidden; text-overflow: ellipsis; z-index: 2; }
  .zoombar { position: absolute; left: 8px; top: 8px; display: flex; border-radius: 14px; overflow: hidden; box-shadow: 0 2px 10px rgba(0, 0, 0, 0.35); }
  .zoombar button { min-width: 44px; min-height: 44px; border: 0; background: var(--float); color: var(--float-text); font: inherit; font-size: 1.2rem; cursor: pointer; }
  .zoombar .pct { font-size: 0.8rem; font-weight: 700; min-width: 56px; border-left: 1px solid #3a3128; border-right: 1px solid #3a3128; }
  .toast { position: absolute; left: 50%; top: 60px; transform: translateX(-50%); margin: 0; width: max-content; max-width: calc(100% - 24px); box-sizing: border-box; padding: 8px 12px; border-radius: 10px;
           background: rgba(20, 16, 12, 0.9); color: #9be3b4; font-size: 0.85rem; pointer-events: none; text-align: center; }
  .error { position: absolute; left: 8px; right: 8px; top: 60px; margin: 0; background: var(--err-bg); color: var(--err); padding: 10px 12px; border-radius: 10px; overflow-wrap: anywhere; z-index: 4; }
  .errbar { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 8px 12px; background: var(--err-bg); color: var(--err); border-bottom: 1px solid var(--line); font-size: 0.88rem; flex: none; }
  .errbar span { overflow-wrap: anywhere; }
  .errbar button { min-height: 36px; padding: 0 12px; border-radius: 8px; border: 1px solid currentColor; background: transparent; color: inherit; font: inherit; font-weight: 600; cursor: pointer; flex: none; }
  .errbar button:disabled { opacity: 0.5; cursor: default; }

  /* ---- the bar under the canvas: layer chips and the actions for the selection (thumb reach) */
  .cbar { position: absolute; left: 0; right: 0; bottom: 0; display: grid; gap: 6px; padding: 6px 6px calc(6px + var(--safe-b)); pointer-events: none; z-index: 3; }
  .cbar > * { pointer-events: auto; }
  .chips { display: flex; gap: 6px; overflow-x: auto; overflow-y: hidden; scrollbar-width: none; overscroll-behavior-x: contain; touch-action: pan-x; }
  .chips::-webkit-scrollbar { display: none; }
  .layerchips { justify-self: stretch; min-width: 0; }
  .lchip { flex: none; display: flex; align-items: center; gap: 6px; min-height: 44px; max-width: 150px; padding: 0 10px 0 6px; border-radius: 22px; border: 1px solid var(--line);
           background: var(--float); color: var(--float-text); font: inherit; font-size: 0.82rem; cursor: pointer; }
  .lchip img { width: 28px; height: 28px; object-fit: contain; background: var(--paper); border-radius: 50%; flex: none; }
  .lchip span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lchip.hid { opacity: 0.55; font-style: italic; }
  .acts { display: flex; gap: 6px; justify-content: flex-end; min-width: 0; }
  .acts button { min-height: 48px; min-width: 48px; padding: 0 14px; border-radius: 14px; border: 1px solid var(--line); background: var(--float); color: var(--float-text);
                 font: inherit; font-size: 0.92rem; cursor: pointer; box-shadow: 0 2px 10px rgba(0, 0, 0, 0.3); white-space: nowrap; }
  .acts .primary { margin-right: auto; }
  .ibtn { min-width: 44px; min-height: 44px; padding: 0 !important; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 1.05rem; cursor: pointer; flex: none; }
  .acts .ibtn { background: var(--float); color: var(--float-text); min-width: 48px; min-height: 48px; }

  /* ---- fine-tune popover */
  .pop { position: absolute; z-index: 5; right: 6px; bottom: calc(var(--cbar-h, 118px) + var(--safe-b)); width: min(360px, calc(100% - 12px)); box-sizing: border-box; max-height: calc(100% - 128px); overflow-y: auto;
         overscroll-behavior: contain; display: grid; gap: 6px; padding: 8px 10px 10px; background: var(--panel); color: var(--text); border: 1px solid var(--line); border-radius: 14px;
         box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5); }
  .pophead { display: flex; align-items: center; gap: 8px; }
  .pophead b { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  /* ---- side / wide panel */
  .panel { min-height: 0; min-width: 0; display: flex; flex-direction: column; background: var(--panel); box-sizing: border-box; border-left: 1px solid var(--line); overflow: hidden; padding-bottom: var(--safe-b); }
  .tabs { display: flex; gap: 6px; padding: 8px 8px 6px; flex: none; }
  .tabs button { flex: 1 1 0; min-width: 0; min-height: 44px; padding: 0 10px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit;
                 white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain; }
  .palette { min-height: 0; display: flex; flex-direction: column; overflow: hidden; background: var(--panel); border-right: 1px solid var(--line); }
  .panelbody { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; padding: 4px 10px 14px; min-width: 0; width: 100%; box-sizing: border-box; overflow-x: hidden; }

  /* ---- bottom sheet (cover screen): over the canvas, its own scroll inside */
  .psheet { position: absolute; z-index: 6; left: 0; right: 0; bottom: 0; display: flex; flex-direction: column; box-sizing: border-box; max-height: 100%;
            background: var(--panel); border-top: 1px solid var(--line); border-radius: 16px 16px 0 0; box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.45);
            padding-bottom: var(--safe-b); transition: height 0.18s ease-out; overflow: hidden; }
  .psheet.dragging { transition: none; }
  .grab { flex: none; height: 28px; display: grid; place-items: center; cursor: ns-resize; touch-action: none; }
  .grab span { width: 48px; height: 5px; border-radius: 3px; background: var(--muted); opacity: 0.7; }

  /* ---- symbol picker: compact 2-row header, searchable grouped set menu, tight virtualised grid */
  .prow { display: flex; gap: 5px; align-items: center; min-width: 0; }
  .ibtn.compact { min-width: 36px; min-height: 36px; font-size: 0.95rem; }
  .chip { flex: none; min-height: 36px; padding: 0 10px; border-radius: 18px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.8rem;
          max-width: 220px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chip.sm { min-height: 30px; padding: 0 8px; font-size: 0.76rem; }

  /* ---- controls */
  input, textarea, select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 8px 10px; min-height: 44px; box-sizing: border-box; max-width: 100%; }
  textarea { width: 100%; resize: vertical; overflow-wrap: anywhere; }
  input[type='range'] { padding: 0; min-height: 36px; width: 100%; accent-color: var(--accent); }
  .panelbody label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  .selname { margin: 0; font-weight: 700; overflow-wrap: anywhere; }
  .stepper { display: grid; grid-template-columns: minmax(64px, 1fr) 48px minmax(60px, 92px) 48px; gap: 6px; align-items: center; }
  .slabel { font-size: 0.85rem; color: var(--muted); }
  /* two numbers side by side, each with its caption above: the fine-tune card stays short */
  .pair { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px; }
  .pair .stepper { grid-template-columns: 44px minmax(0, 1fr) 44px; gap: 4px 4px; }
  .pair .slabel { grid-column: 1 / -1; font-size: 0.75rem; line-height: 1.1; }
  .pair .stepper.colour { grid-template-columns: 56px minmax(0, 1fr); }
  .pair .stepper.colour input { width: 56px; padding: 2px; }
  .orig { min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.85rem; cursor: pointer; padding: 0 6px; min-width: 0; }
  .stepper button { min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 1.2rem; cursor: pointer; }
  .stepper input { width: 100%; text-align: center; padding: 6px 4px; }
  .quick { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; min-width: 0; max-width: 100%; }
  .quick select { flex: 1 1 100%; width: 100%; min-width: 0; max-width: 100%; text-overflow: ellipsis; }
  .quick button, .comps button, .wbtn { min-height: 40px; padding: 0 10px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.86rem; max-width: 100%; box-sizing: border-box; }
  .quick > button { flex: 1 1 auto; }
  .quick button:disabled { opacity: 0.4; cursor: default; }
  .on { background: var(--accent) !important; color: var(--on-accent) !important; border-color: var(--accent) !important; font-weight: 700; }
  .color { display: flex !important; align-items: center; gap: 8px; font-size: 0.85rem; color: var(--muted); }
  .color input { width: 52px; padding: 2px; min-height: 44px; }
  .op { display: flex !important; align-items: center; gap: 6px; flex: 1 1 160px; font-size: 0.85rem; color: var(--muted); }
  .danger { color: var(--danger) !important; }
  .primary { background: var(--accent) !important; color: var(--on-accent) !important; border: 0 !important; font-weight: 700; }
  .muted { color: var(--muted); font-size: 0.82rem; margin: 0; }
  .link { background: none; border: 0; color: var(--focus); cursor: pointer; text-decoration: underline; padding: 0 4px; min-height: 44px; font: inherit; }
  h4 { margin: 6px 0 0; font-size: 0.8rem; color: var(--muted); text-transform: uppercase; letter-spacing: .05em; }
  .comps { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .comps button { width: 100%; text-align: left; overflow-wrap: anywhere; }

  /* ---- actions (hold a symbol, or "More") */
  .scrim { position: fixed; inset: 0; z-index: 40; border: 0; background: rgba(0, 0, 0, 0.45); }
  .actions { position: fixed; z-index: 41; left: 50%; bottom: 0; transform: translateX(-50%); width: min(100%, 520px); box-sizing: border-box;
             background: var(--panel); color: var(--text); border-radius: 18px 18px 0 0; padding: 12px 12px calc(14px + var(--safe-b));
             display: grid; gap: 10px; box-shadow: 0 -10px 30px rgba(0, 0, 0, 0.5); max-height: 90%; overflow-y: auto; overscroll-behavior: contain; }
  .ahead { display: flex; align-items: center; gap: 10px; }
  .ahead img { background: var(--paper); border-radius: 8px; object-fit: contain; }
  .ahead b { flex: 1; overflow-wrap: anywhere; }
  .ahead button { min-height: 44px; padding: 0 18px; border-radius: 12px; cursor: pointer; font: inherit; }
  .agrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(104px, 1fr)); gap: 6px; }
  .agrid button { min-height: 48px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.9rem; cursor: pointer; padding: 0 6px; }

  button:focus-visible, input:focus-visible, textarea:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  @media (hover: hover) { .sym:hover, .chip:hover, .quick button:hover:not(:disabled) { border-color: var(--accent); } }
  @media (prefers-reduced-motion: reduce) { .sym:active { transform: none; } .psheet { transition: none; } }

</style>
