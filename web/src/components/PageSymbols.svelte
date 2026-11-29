<script lang="ts">
  // Symbols on the page while reading: the full symbol library in a floating window (the same browser as
  // the lab view: grouped sets, search, date and verification filters, source panel), and symbols placed on
  // the deep-zoom page itself. Placed symbols are pinned to the parchment (page-image fractions), so they
  // stay put through zoom, rotation and mirroring; drag to move, the corner to size, the top dot to turn.
  import OpenSeadragon from 'openseadragon';
  import { onMount, untrack } from 'svelte';
  import { api, ApiError } from '../lib/api';
  import { baseSize, normalizeSymbolSvg, svgUrl, type SymbolItem, type SymbolSet } from '../lib/lab';
  import { dateBadge } from '../lib/provenance';
  import { MAX_W, MIN_W, heightFrac, loadPlaced, newId, savePlaced, type PlacedSymbol } from '../lib/pagesyms';
  import SymbolBrowser from './SymbolBrowser.svelte';
  import { extraView } from '../lib/extras';
  import { feat } from '../lib/featurestore.svelte';
  import { viewEnabled } from '../lib/features';
  const labView = $derived(viewEnabled(feat.f, 'lab') ? extraView('lab') ?? null : null);

  let { viewer, m, page, imageW, imageH, open = $bindable(false), count = $bindable(0), inset = $bindable({ left: 0, right: 0 }) }: {
    viewer: any; m: string; page: string; imageW: number; imageH: number; open?: boolean; count?: number;
    /** Space the page view gives up to a docked library. */
    inset?: { left: number; right: number };
  } = $props();

  const store = {
    get: (k: string) => { try { return localStorage.getItem(k); } catch { return null; } },
    set: (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* no storage */ } },
  };

  // ---- the library
  let sets = $state<SymbolSet[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let browser: SymbolBrowser | undefined = $state();
  const items = $derived(new Map(sets.flatMap((s) => s.items).map((i) => [i.key, i])));
  const setName = (key: string) => sets.find((s) => key.startsWith(`${s.id}:`))?.name ?? '';
  async function loadSets() {
    loading = true; error = null;
    try { sets = await api.symbols(m); } catch (e) { error = e instanceof ApiError ? e.message : String(e); } finally { loading = false; }
  }

  // ---- placed symbols (this page)
  let placed = $state<PlacedSymbol[]>(untrack(() => loadPlaced(m, page)));   // the viewer is rebuilt per page
  let selId = $state<string | null>(null);
  const sel = $derived(placed.find((p) => p.id === selId) ?? null);
  const selItem = $derived(sel ? items.get(sel.key) ?? null : null);
  $effect(() => { count = placed.length; });
  function commit(list: PlacedSymbol[]) { placed = list; savePlaced(m, page, list); }
  function patch(id: string, ch: Partial<PlacedSymbol>) { commit(placed.map((p) => (p.id === id ? { ...p, ...ch } : p))); }

  onMount(() => { if (open || placed.length) loadSets(); });
  $effect(() => { if (open && !sets.length && !loading && !error) loadSets(); });
  $effect(() => { store.set('ws-symdock-open', open ? '1' : '0'); });

  // Each symbol cropped to its ink (with a small margin), so the box and handles hug what you see.
  const tight = new Map<string, { url: string; aspect: number }>();
  function tightOf(it: SymbolItem) {
    let t = tight.get(it.key);
    if (!t) {
      const svg = normalizeSymbolSvg(it.svg, 0.06).svg;
      const b = baseSize(svg);
      t = { url: svgUrl(svg), aspect: b.w / Math.max(b.h, 1) };
      tight.set(it.key, t);
    }
    return t;
  }
  const urlOf = (it: SymbolItem) => tightOf(it).url;
  const aspectOf = (it: SymbolItem | undefined) => (it ? tightOf(it).aspect : 1);

  // ---- coordinates
  const tiled = () => viewer?.world?.getItemAt(0);
  function clientToFrac(x: number, y: number): { x: number; y: number } | null {
    const t = tiled();
    if (!t) return null;
    const r = viewer.element.getBoundingClientRect();
    const vp = viewer.viewport.pointFromPixel(new OpenSeadragon.Point(x - r.left, y - r.top), true);
    const px = t.viewportToImageCoordinates(vp);
    return { x: px.x / imageW, y: px.y / imageH };
  }
  function rectOf(p: PlacedSymbol) {
    const t = tiled();
    const hf = heightFrac(p, aspectOf(items.get(p.key)), imageW, imageH);
    const a = t.imageToViewportCoordinates((p.cx - p.w / 2) * imageW, (p.cy - hf / 2) * imageH);
    const b = t.imageToViewportCoordinates((p.cx + p.w / 2) * imageW, (p.cy + hf / 2) * imageH);
    return new OpenSeadragon.Rect(a.x, a.y, Math.max(1e-5, b.x - a.x), Math.max(1e-5, b.y - a.y));
  }
  /** The visible page width as a fraction of the image (to size a newly placed symbol to the view). */
  function visibleWidthFrac(): number {
    const t = tiled();
    if (!t) return 0.3;
    const b = viewer.viewport.getBounds(true);
    const ib = t.getBounds(true);
    return Math.min(1, b.width / Math.max(ib.width, 1e-6));
  }

  // ---- placing
  function place(key: string, at?: { x: number; y: number }) {
    if (!viewer || !tiled()) return;
    const c = at ?? (() => { const vc = viewer.viewport.getCenter(true); const px = tiled().viewportToImageCoordinates(vc); return { x: px.x / imageW, y: px.y / imageH }; })();
    const w = Math.min(MAX_W, Math.max(MIN_W, visibleWidthFrac() * 0.12));
    const p: PlacedSymbol = { id: newId(), key, cx: c.x, cy: c.y, w, rot: 0, flip: false, opacity: 1, color: null };
    commit([...placed, p]);
    selId = p.id;
  }
  /** A symbol dragged from the library onto the page. */
  export function dropAt(clientX: number, clientY: number, key: string) {
    const f = clientToFrac(clientX, clientY);
    if (f) place(key, f);
  }
  function duplicate() {
    if (!sel) return;
    const p = { ...sel, id: newId(), cx: sel.cx + sel.w * 0.3, cy: sel.cy + sel.w * 0.3 * (imageW / imageH) };
    commit([...placed, p]); selId = p.id;
  }
  function remove() { if (!sel) return; commit(placed.filter((p) => p.id !== sel.id)); selId = null; }
  function clearAll() { if (placed.length && confirm(`Remove all ${placed.length} symbols from this page?`)) { commit([]); selId = null; } }

  // ---- overlays: one per placed symbol, rebuilt when the list, selection or symbols change
  type Drag = { id: string; kind: 'move' | 'size' | 'turn'; x0: number; y0: number; p0: PlacedSymbol; f0: { x: number; y: number } | null; cx: number; cy: number; d0: number; a0: number };
  let drag: Drag | null = null;
  const els = new Map<string, HTMLElement>();
  $effect(() => {
    const v = viewer;
    const list = placed, s = selId, its = items;
    if (!v || !tiled() || !its.size) return;
    const made: HTMLElement[] = [];
    els.clear();
    for (const p of list) {
      const it = its.get(p.key);
      if (!it) continue;
      const el = document.createElement('div');
      el.className = 'psym' + (p.id === s ? ' sel' : '');
      el.dataset.test = `page-sym-${p.id}`;
      el.title = `${it.name}${setName(p.key) ? ` · ${setName(p.key)}` : ''} (drag to move)`;
      el.style.opacity = String(p.opacity);
      const ink = document.createElement('div');
      ink.className = 'psym-ink';
      ink.style.transform = `rotate(${p.rot}deg) scaleX(${p.flip ? -1 : 1})`;
      const u = urlOf(it);
      if (p.color) {
        ink.style.background = p.color;
        ink.style.setProperty('-webkit-mask', `url("${u}") center / contain no-repeat`);
        ink.style.setProperty('mask', `url("${u}") center / contain no-repeat`);
      } else {
        ink.style.backgroundImage = `url("${u}")`;
      }
      el.appendChild(ink);
      if (p.id === s) {
        const size = document.createElement('div'); size.className = 'psym-h size'; size.dataset.h = 'size'; size.title = 'Drag to size'; size.dataset.test = 'page-sym-size';
        const turn = document.createElement('div'); turn.className = 'psym-h turn'; turn.dataset.h = 'turn'; turn.title = 'Drag to turn'; turn.dataset.test = 'page-sym-turn';
        el.append(size, turn);
      }
      el.addEventListener('pointerdown', (e) => down(e, p.id));
      el.addEventListener('pointermove', move);
      el.addEventListener('pointerup', up);
      el.addEventListener('pointercancel', up);
      el.addEventListener('wheel', (e) => wheel(e, p.id), { passive: false });
      el.addEventListener('click', (e) => e.stopPropagation());
      v.addOverlay({ element: el, location: rectOf(p) });
      els.set(p.id, el);
      made.push(el);
    }
    return () => { for (const el of made) { try { v.removeOverlay(el); } catch { /* viewer gone */ } } };
  });

  function down(e: PointerEvent, id: string) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.stopPropagation(); e.preventDefault();
    const p = placed.find((q) => q.id === id);
    const el = els.get(id);
    if (!p || !el) return;
    el.setPointerCapture(e.pointerId);
    const r = el.getBoundingClientRect();
    const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    const h = (e.target as HTMLElement).dataset?.h;
    drag = { id, kind: h === 'size' ? 'size' : h === 'turn' ? 'turn' : 'move', x0: e.clientX, y0: e.clientY, p0: { ...p }, f0: clientToFrac(e.clientX, e.clientY),
             cx, cy, d0: Math.hypot(e.clientX - cx, e.clientY - cy) || 1, a0: Math.atan2(e.clientY - cy, e.clientX - cx) };
  }
  const live = (d: Drag): PlacedSymbol => ({ ...d.p0, ...((d as any).cur ?? {}) });
  function move(e: PointerEvent) {
    if (!drag) return;
    e.stopPropagation();
    const d = drag;
    let ch: Partial<PlacedSymbol> = {};
    if (d.kind === 'move') {
      const f = clientToFrac(e.clientX, e.clientY);
      if (f && d.f0) ch = { cx: d.p0.cx + (f.x - d.f0.x), cy: d.p0.cy + (f.y - d.f0.y) };
    } else if (d.kind === 'size') {
      const k = Math.hypot(e.clientX - d.cx, e.clientY - d.cy) / d.d0;
      ch = { w: Math.min(MAX_W, Math.max(MIN_W, d.p0.w * k)) };
    } else {
      const a = Math.atan2(e.clientY - d.cy, e.clientX - d.cx);
      ch = { rot: Math.round(((((d.p0.rot + ((a - d.a0) * 180) / Math.PI) % 360) + 360) % 360)) };
    }
    (d as any).cur = ch;
    const p = live(d);
    const el = els.get(d.id);
    if (!el) return;
    if (ch.rot !== undefined) (el.firstChild as HTMLElement).style.transform = `rotate(${p.rot}deg) scaleX(${p.flip ? -1 : 1})`;
    else viewer.updateOverlay(el, rectOf(p));
  }
  function up(e: PointerEvent) {
    if (!drag) return;
    e.stopPropagation();
    const d = drag;
    drag = null;
    const cur = (d as any).cur as Partial<PlacedSymbol> | undefined;
    if (cur) patch(d.id, cur);
    selId = d.id;   // select on release, so one press can grab and drag
  }
  function wheel(e: WheelEvent, id: string) {
    if (selId !== id) return;
    e.preventDefault(); e.stopPropagation();
    const p = placed.find((q) => q.id === id);
    if (!p) return;
    const k = e.deltaY < 0 ? 1.1 : 1 / 1.1;
    if (e.shiftKey) patch(id, { rot: Math.round((((p.rot + (e.deltaY < 0 ? 5 : -5)) % 360) + 360) % 360) });
    else patch(id, { w: Math.min(MAX_W, Math.max(MIN_W, p.w * k)) });
  }
  // A tap on the bare page deselects.
  $effect(() => {
    const v = viewer;
    if (!v) return;
    const h = (e: any) => { if (e.quick && selId) selId = null; };
    v.addHandler('canvas-click', h);
    return () => v.removeHandler('canvas-click', h);
  });
  function onKey(e: KeyboardEvent) {
    if (!sel) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return;
    const step = (e.shiftKey ? 0.02 : 0.004);
    if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); remove(); }
    else if (e.key === 'Escape') selId = null;
    else if (e.key === 'ArrowLeft') { e.preventDefault(); patch(sel.id, { cx: sel.cx - step }); }
    else if (e.key === 'ArrowRight') { e.preventDefault(); patch(sel.id, { cx: sel.cx + step }); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); patch(sel.id, { cy: sel.cy - step }); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); patch(sel.id, { cy: sel.cy + step }); }
    else if (e.key === '[' ) patch(sel.id, { rot: (sel.rot + 345) % 360 });
    else if (e.key === ']') patch(sel.id, { rot: (sel.rot + 15) % 360 });
    else if (e.key === '-' ) patch(sel.id, { w: Math.max(MIN_W, sel.w / 1.15) });
    else if (e.key === '=' || e.key === '+') patch(sel.id, { w: Math.min(MAX_W, sel.w * 1.15) });
  }

  // ---- the library window. Desktop: floating (drag the title bar, resize from the right edge, bottom edge
  //  or corner) or docked to the left / right side of the page (the page view shrinks to make room; drag the
  //  inner edge to size it). Drag the title bar to a side edge to dock, or away from it to float again.
  //  Phone: a bottom sheet. Sizes are set only by the user's own drags (no size feedback from layout).
  let vw = $state(typeof innerWidth === 'number' ? innerWidth : 1200);
  let vh = $state(typeof innerHeight === 'number' ? innerHeight : 800);
  $effect(() => { const r = () => { vw = innerWidth; vh = innerHeight; }; addEventListener('resize', r); return () => removeEventListener('resize', r); });
  const narrow = $derived(vw < 700);
  type Win = { mode: 'float' | 'left' | 'right'; x: number; y: number; w: number; h: number; dw: number };
  const DEF: Win = { mode: 'right', x: -1, y: 72, w: 380, h: 560, dw: 360 };
  const saved = (() => { try { const o = JSON.parse(store.get('ws-symdock-win') ?? 'null'); return o && typeof o.w === 'number' ? { ...DEF, ...o } : null; } catch { return null; } })();
  let win = $state<Win>(saved ?? DEF);
  const persist = () => store.set('ws-symdock-win', JSON.stringify(win));
  const docked = $derived(!narrow && win.mode !== 'float');
  // Floating: always fully on screen.
  const fW = $derived(Math.min(Math.max(280, win.w), vw - 16));
  const fH = $derived(Math.min(Math.max(240, win.h), vh - 16));
  const fX = $derived(Math.max(8, Math.min(vw - fW - 8, win.x < 0 ? vw - fW - 80 : win.x)));
  const fY = $derived(Math.max(8, Math.min(vh - fH - 8, win.y)));
  /** Docked width, at most 60% of the window. */
  const dW = $derived(Math.min(Math.max(260, win.dw), Math.round(vw * 0.6)));
  /** Space the page view gives up to a docked library (read by the viewer). */
  $effect(() => { inset = open && docked ? (win.mode === 'left' ? { left: dW, right: 0 } : { left: 0, right: dW }) : { left: 0, right: 0 }; });

  let dockEl: HTMLElement | undefined = $state();
  type WinDrag = { kind: 'move' | 'e' | 's' | 'se' | 'dock'; x0: number; y0: number; w0: Win; r0: DOMRect };
  let wd: WinDrag | null = null;
  let snap = $state<'left' | 'right' | null>(null);
  const area = () => (viewer?.element?.parentElement as HTMLElement | undefined)?.getBoundingClientRect();
  function winDown(e: PointerEvent, kind: WinDrag['kind']) {
    if (narrow || (kind === 'move' && (e.target as HTMLElement).closest('button, a'))) return;
    e.preventDefault(); e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    wd = { kind, x0: e.clientX, y0: e.clientY, w0: { ...win }, r0: dockEl!.getBoundingClientRect() };
  }
  function winMove(e: PointerEvent) {
    if (!wd) return;
    e.stopPropagation();
    const dx = e.clientX - wd.x0, dy = e.clientY - wd.y0, w0 = wd.w0;
    if (wd.kind === 'move') {
      if (w0.mode !== 'float') {
        if (Math.hypot(dx, dy) < 24) return;   // a small tug keeps it docked
        // pull out to float under the pointer
        wd.w0 = { ...w0, mode: 'float', x: e.clientX - Math.min(w0.w, 380) / 2, y: e.clientY - 18, w: Math.min(w0.w, 380) };
        wd.x0 = e.clientX; wd.y0 = e.clientY;
        win = wd.w0;
        return;
      }
      win = { ...w0, x: w0.x < 0 ? wd.r0.left + dx : w0.x + dx, y: w0.y + dy };
      const a = area();
      snap = a && e.clientX < a.left + 28 ? 'left' : a && e.clientX > a.right - 28 ? 'right' : null;
    } else if (wd.kind === 'dock') {
      win = { ...w0, dw: w0.mode === 'left' ? w0.dw + dx : w0.dw - dx };
    } else {
      const left = w0.x < 0 ? wd.r0.left : w0.x;
      win = { ...w0, x: left, w: wd.kind === 's' ? w0.w : wd.r0.width + dx, h: wd.kind === 'e' ? w0.h : wd.r0.height + dy };
    }
  }
  function winUp(e: PointerEvent) {
    if (!wd) return;
    e.stopPropagation();
    if (wd.kind === 'move' && snap) win = { ...win, mode: snap };
    else if (wd.kind === 'dock') win = { ...win, dw: dW };
    else if (win.mode === 'float') win = { ...win, x: fX, y: fY, w: fW, h: fH };
    wd = null; snap = null;
    persist();
  }
  function setMode(mode: Win['mode']) { win = { ...win, mode }; persist(); }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  {#if snap}<div class="snapghost {snap}" style:width={`${dW}px`} aria-hidden="true"></div>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="symdock" class:narrow class:docked class:left={docked && win.mode === 'left'} class:right={docked && win.mode === 'right'} bind:this={dockEl}
       role="dialog" tabindex="-1" aria-label="Symbol library" data-test="reader-symbol-dock" data-mode={narrow ? 'sheet' : win.mode}
       style:left={narrow || docked ? null : `${fX}px`} style:top={narrow || docked ? null : `${fY}px`}
       style:width={narrow ? null : docked ? `${dW}px` : `${fW}px`} style:height={narrow || docked ? null : `${fH}px`}
       onpointerdown={(e) => e.stopPropagation()} onwheel={(e) => e.stopPropagation()}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header class="dockhead" data-test="reader-symbol-head" onpointerdown={(e) => winDown(e, 'move')} onpointermove={winMove} onpointerup={winUp} onpointercancel={winUp}>
      <strong>Symbol library</strong>
      <span class="dockhint">{narrow ? 'Tap a symbol to place it' : docked ? 'Drag title to float' : 'Drag title to a side to dock'}</span>
      {#if placed.length}<button type="button" class="dbtn" title="Remove every symbol from this page" onclick={clearAll}>Clear {placed.length}</button>{/if}
      {#if !narrow}
        <button type="button" class="dbtn" class:on={docked && win.mode === 'left'} title="Dock on the left" aria-label="Dock on the left" data-test="dock-left" onclick={() => setMode('left')}>◧</button>
        <button type="button" class="dbtn" class:on={!docked} title="Float" aria-label="Float" data-test="dock-float" onclick={() => setMode('float')}>❐</button>
        <button type="button" class="dbtn" class:on={docked && win.mode === 'right'} title="Dock on the right" aria-label="Dock on the right" data-test="dock-right" onclick={() => setMode('right')}>◨</button>
      {/if}
      {#if labView}<a class="dbtn" href={`#/m/${encodeURIComponent(m)}/lab`} title={`Open the ${labView.label.toLowerCase()}`}>Lab</a>{/if}
      <button type="button" class="dbtn" aria-label="Close the symbol library" data-test="reader-symbol-close" onclick={() => (open = false)}>✕</button>
    </header>
    <div class="dockbody">
      <SymbolBrowser bind:this={browser} {m} {sets} {loading} {error} onRetry={loadSets} onPick={(k) => place(k)} pickLabel="Place on page" pickHint="Tap or press Enter to place on the page" />
    </div>
    {#if !narrow}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      {#if docked}
        <div class="grip dock" data-test="dock-resize" title="Drag to resize" onpointerdown={(e) => winDown(e, 'dock')} onpointermove={winMove} onpointerup={winUp} onpointercancel={winUp}></div>
      {:else}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grip e" title="Drag to resize" onpointerdown={(e) => winDown(e, 'e')} onpointermove={winMove} onpointerup={winUp} onpointercancel={winUp}></div>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grip s" title="Drag to resize" onpointerdown={(e) => winDown(e, 's')} onpointermove={winMove} onpointerup={winUp} onpointercancel={winUp}></div>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="grip se" data-test="float-resize" title="Drag to resize" onpointerdown={(e) => winDown(e, 'se')} onpointermove={winMove} onpointerup={winUp} onpointercancel={winUp}></div>
      {/if}
    {/if}
  </div>
{/if}

{#if sel}
  {@const bd = selItem ? dateBadge(selItem.provenance) : null}
  <div class="symbar" role="toolbar" tabindex="-1" style:left={`${12 + inset.left}px`} style:max-width={`min(760px, calc(100% - ${24 + inset.left + inset.right}px))`} aria-label="Placed symbol" data-test="page-sym-toolbar" onpointerdown={(e) => e.stopPropagation()}>
    <div class="sbid">
      {#if selItem}<span class="sbthumb" style:background-image={`url("${urlOf(selItem)}")`}></span>{/if}
      <span class="sbtxt"><strong>{selItem?.name ?? sel.key}</strong><small>{setName(sel.key)}{bd ? ` · ${bd}` : ''}</small></span>
      <button type="button" title="Source, date and provenance" data-test="page-sym-info" onclick={() => { if (!open) open = true; setTimeout(() => browser?.showInfo(sel.key), 30); }}>i</button>
    </div>
    <button type="button" title="Smaller (−)" onclick={() => patch(sel.id, { w: Math.max(MIN_W, sel.w / 1.15) })}>−</button>
    <button type="button" title="Larger (+)" onclick={() => patch(sel.id, { w: Math.min(MAX_W, sel.w * 1.15) })}>＋</button>
    <button type="button" title="Turn left 15° ([)" onclick={() => patch(sel.id, { rot: (sel.rot + 345) % 360 })}>↺</button>
    <label class="ang" title="Angle">
      <input type="number" min="0" max="359" step="1" value={sel.rot} aria-label="Angle in degrees"
             onchange={(e) => patch(sel.id, { rot: ((Math.round(Number(e.currentTarget.value) || 0) % 360) + 360) % 360 })} />°
    </label>
    <button type="button" title="Turn right 15° (])" onclick={() => patch(sel.id, { rot: (sel.rot + 15) % 360 })}>↻</button>
    <button type="button" class:on={sel.flip} title="Mirror" onclick={() => patch(sel.id, { flip: !sel.flip })}>⇋</button>
    <label class="op" title="Opacity">◐ <input type="range" min="0.1" max="1" step="0.05" value={sel.opacity} aria-label="Opacity"
           oninput={(e) => patch(sel.id, { opacity: Number(e.currentTarget.value) })} /></label>
    <label class="col" title="Ink colour"><input type="color" value={sel.color ?? '#1d150b'} aria-label="Ink colour"
           onchange={(e) => patch(sel.id, { color: e.currentTarget.value })} /></label>
    {#if sel.color}<button type="button" title="Original ink" onclick={() => patch(sel.id, { color: null })}>⟲</button>{/if}
    <button type="button" title="Duplicate" onclick={duplicate}>⧉</button>
    <button type="button" class="danger" title="Remove (Delete)" data-test="page-sym-delete" onclick={remove}>🗑</button>
    <button type="button" aria-label="Done" onclick={() => (selId = null)}>✓</button>
  </div>
{/if}

<style>
  :global(.psym) { position: relative; cursor: grab; touch-action: none; }
  :global(.psym:active) { cursor: grabbing; }
  :global(.psym .psym-ink) { position: absolute; inset: 0; background-repeat: no-repeat; background-position: center; background-size: contain; pointer-events: none; }
  :global(.psym.sel) { outline: 2px dashed #2f8fe0; outline-offset: 2px; }
  :global(.psym .psym-h) { position: absolute; width: 18px; height: 18px; border-radius: 50%; background: #2f8fe0; border: 2px solid #fff; box-shadow: 0 1px 4px rgba(0,0,0,.6); touch-action: none; }
  :global(.psym .psym-h.size) { right: -12px; bottom: -12px; cursor: nwse-resize; }
  :global(.psym .psym-h.turn) { left: 50%; top: -28px; margin-left: -9px; cursor: grab; background: var(--accent); }

  .symdock { position: fixed; z-index: 60; box-sizing: border-box; display: flex; flex-direction: column; min-width: 0; min-height: 0;
             background: var(--panel); color: var(--text); border: 1px solid var(--line); border-radius: 14px; box-shadow: 0 14px 40px rgba(0,0,0,.6); overflow: hidden; }
  .symdock.docked { position: absolute; top: 0; bottom: 0; border-radius: 0; box-shadow: none; z-index: 40; }
  .symdock.docked.right { right: 0; border-width: 0 0 0 1px; }
  .symdock.docked.left { left: 0; border-width: 0 1px 0 0; }
  .symdock.narrow { left: 0; right: 0; bottom: 0; top: auto; width: auto; height: 55%; border-radius: 16px 16px 0 0; }
  .grip { position: absolute; z-index: 2; touch-action: none; }
  .grip.e { top: 40px; bottom: 14px; right: 0; width: 8px; cursor: ew-resize; }
  .grip.s { left: 14px; right: 14px; bottom: 0; height: 8px; cursor: ns-resize; }
  .grip.se { right: 0; bottom: 0; width: 18px; height: 18px; cursor: nwse-resize;
             background: linear-gradient(135deg, transparent 50%, var(--muted) 50%, var(--muted) 58%, transparent 58%, transparent 70%, var(--muted) 70%, var(--muted) 78%, transparent 78%); }
  .grip.dock { top: 0; bottom: 0; width: 8px; cursor: ew-resize; }
  .symdock.right .grip.dock { left: -4px; }
  .symdock.left .grip.dock { right: -4px; }
  .grip.dock:hover, .grip.e:hover, .grip.s:hover { background: rgba(232, 176, 75, 0.35); }
  .snapghost { position: absolute; top: 0; bottom: 0; z-index: 39; background: rgba(232, 176, 75, 0.18); border: 2px dashed var(--accent); pointer-events: none; box-sizing: border-box; }
  .snapghost.left { left: 0; }
  .snapghost.right { right: 0; }
  .dbtn.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .dockhead { display: flex; align-items: center; gap: 6px; padding: 6px 8px; background: var(--panel-2); border-bottom: 1px solid var(--line); cursor: move; user-select: none; touch-action: none; flex: none; }
  .symdock.narrow .dockhead { cursor: default; }
  .dockhead strong { font-size: 0.9rem; white-space: nowrap; }
  .dockhint { flex: 1; min-width: 0; font-size: 0.72rem; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dbtn { min-height: 32px; min-width: 32px; padding: 0 9px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel); color: var(--text); font: inherit; font-size: 0.78rem; cursor: pointer; display: inline-grid; place-items: center; text-decoration: none; }
  .dockbody { flex: 1; min-height: 0; display: flex; flex-direction: column; }

  .symbar { position: absolute; z-index: 61; left: 12px; top: 10px; display: flex; align-items: center; gap: 4px; flex-wrap: wrap; justify-content: center;
            max-width: min(760px, calc(100% - 24px)); justify-content: flex-start; padding: 6px 8px; border-radius: 14px; background: rgba(26, 22, 18, 0.94); color: #f1e9da; border: 1px solid rgba(232, 176, 75, 0.5); box-shadow: 0 8px 24px rgba(0,0,0,.55); }
  .symbar button, .symbar label { min-height: 36px; min-width: 36px; padding: 0 8px; border-radius: 9px; border: 1px solid rgba(255,255,255,.18); background: rgba(255,255,255,.06); color: inherit; font: inherit; font-size: 0.9rem; cursor: pointer; display: inline-flex; align-items: center; gap: 4px; justify-content: center; }
  .symbar button.on { background: var(--accent); color: var(--on-accent); }
  .symbar .danger { color: #ffb4a8; }
  .sbid { display: flex; align-items: center; gap: 6px; padding-right: 4px; margin-right: 2px; border-right: 1px solid rgba(255,255,255,.15); min-width: 0; }
  .sbthumb { width: 32px; height: 32px; border-radius: 6px; background-color: #fbf7ec; background-size: contain; background-repeat: no-repeat; background-position: center; flex: none; }
  .sbtxt { display: grid; min-width: 0; max-width: 200px; }
  .sbtxt strong { font-size: 0.84rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sbtxt small { font-size: 0.7rem; opacity: 0.75; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ang input { width: 46px; background: transparent; border: 0; color: inherit; font: inherit; text-align: right; }
  .op input { width: 80px; accent-color: var(--accent); }
  .col input { width: 26px; height: 22px; padding: 0; border: 0; background: none; }
</style>
