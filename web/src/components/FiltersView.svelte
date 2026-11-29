<script lang="ts">
  // The Filters screen: one page shown through every image filter, flipped, compared two at a time, with the
  // traced strokes optionally on top. State that belongs in the link (shown layer, compare layer) comes in as
  // props and goes out through onRoute; everything else is local.
  import { onDestroy, onMount, untrack } from 'svelte';
  import { api, ApiError, type PageDetail } from '../lib/api';
  import type { Pt } from '../lib/coords';
  import {
    groupLabel, groupLayers, withQuick, withPins, loadPins, savePins, togglePin, loadStrokePref, ORIGINAL_ID, originalLayer, parseLayers, pickCompare, pickLayer, saveStrokePref,
    stepLayer, type FilterLayer, type LayersState,
  } from '../lib/layers';
  import { correctionNote, type Correction, type OverlayMeta } from '../lib/overlay';
  import FilterCanvas from './FilterCanvas.svelte';
  import LayerThumb from './LayerThumb.svelte';

  let { m, p, l = null, c = null, onRoute }: {
    m: string; p: string; l?: string | null; c?: string | null; onRoute: (l: string | null, c: string | null) => void;
  } = $props();

  const STROKES = 'inktrace';
  const POLL_MS = 5000;

  let detail = $state<PageDetail | null>(null);
  let loadError = $state<string | null>(null);
  let ls = $state<LayersState>({ status: 'pending', version: '', layers: [], error: null });
  let asked = $state(false);
  let netError = $state<string | null>(null);
  let startedAt = $state(Date.now());
  let now = $state(Date.now());
  let metas = $state<OverlayMeta[]>([]);
  let pref = $state(loadStrokePref());
  let frac = $state(0.5);
  let side = $state<'a' | 'b'>('b');
  let infoOpen = $state(false);
  let ctl = $state<{ fit: () => void; zoomBy: (k: number) => void } | null>(null);
  let stripEl: HTMLElement | undefined = $state();
  let note = $state<string | null>(null);
  let noteTimer: ReturnType<typeof setTimeout> | undefined;

  const original = $derived(detail ? originalLayer(detail.tiles_url, m, p) : null);
  const all = $derived<FilterLayer[]>(original ? [original, ...ls.layers] : []);
  const curId = $derived(pickLayer(all, l, ORIGINAL_ID) ?? ORIGINAL_ID);
  const cmpId = $derived(c && c !== curId ? pickLayer(all, c, null) : null);
  const cur = $derived(all.find((x) => x.id === curId) ?? null);
  const cmp = $derived(cmpId ? all.find((x) => x.id === cmpId) ?? null : null);
  let pins = $state<string[]>([]);
  $effect(() => { pins = loadPins(m); });
  function pin(id: string) { pins = togglePin(pins, id); savePins(m, pins); }
  const blocks = $derived(withPins(withQuick(groupLayers(all), all), all, pins));
  const waiting = $derived(ls.status === 'pending' && !netError);
  const strokesMeta = $derived(metas.find((x) => x.layer === STROKES) ?? null);
  const prefs = $derived({ [STROKES]: { on: pref.on && !!strokesMeta, opacity: pref.opacity } });
  const elapsed = $derived(Math.max(0, Math.round((now - startedAt) / 1000)));

  // --- loading ---------------------------------------------------------------------------
  let alive = true;
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let tick: ReturnType<typeof setInterval> | undefined;
  let epoch = 0;

  async function fetchLayers(render: boolean, full = false) {
    const my = epoch;
    try {
      const s = parseLayers(await api.pageLayers(m, p, render, full), m, p);
      if (!alive || my !== epoch) return;
      netError = null; asked = true;
      if (ls.status !== 'pending' && s.status === 'pending') startedAt = Date.now();
      ls = s;
      if (s.status === 'pending' || (s.partial && s.running)) pollTimer = setTimeout(() => fetchLayers(false), POLL_MS);
    } catch (e) {
      if (!alive || my !== epoch) return;
      netError = e instanceof ApiError ? e.message : String(e);
      asked = true;
      // A dropped connection while rendering is worth another try; a refusal is not.
      if (!(e instanceof ApiError) || e.status >= 500) pollTimer = setTimeout(() => fetchLayers(false), POLL_MS * 2);
    }
  }
  /** Only the pre-rendered filters are here: render the rest (the pre-rendered ones stay usable). */
  function renderRest() { clearTimeout(pollTimer); startedAt = Date.now(); ls = { ...ls, running: true }; fetchLayers(true, true); }
  function retry() { clearTimeout(pollTimer); netError = null; ls = { ...ls, status: 'pending', error: null }; startedAt = Date.now(); fetchLayers(true); }

  $effect(() => {
    // Page changed (m, p): start over. Only m and p are dependencies; the rest is written, never tracked.
    const mm = m, pp = p;
    untrack(() => {
      epoch++; clearTimeout(pollTimer);
      detail = null; loadError = null; metas = []; asked = false; netError = null;
      ls = { status: 'pending', version: '', layers: [], error: null }; startedAt = Date.now(); now = startedAt;
      api.page(mm, pp).then((d) => { if (alive && mm === m && pp === p) detail = d; }, (e) => { loadError = e instanceof ApiError ? e.message : String(e); });
      api.pageOverlays(mm, pp).then((o) => { if (alive && mm === m && pp === p) metas = o; }, () => {});
      fetchLayers(true);
    });
  });
  onMount(() => { tick = setInterval(() => (now = Date.now()), 1000); });
  onDestroy(() => { alive = false; epoch++; clearTimeout(pollTimer); clearInterval(tick); clearTimeout(noteTimer); });

  // --- choosing layers ----------------------------------------------------------------------
  const routeOf = (a: string, b: string | null) => onRoute(a === ORIGINAL_ID ? null : a, b);
  function show(id: string) {
    if (cmpId) {
      const r = pickCompare(curId, cmpId, side, id);
      routeOf(r.a, r.b);
    } else routeOf(id, null);
  }
  function flip(dir: 'next' | 'prev') {
    if (cmpId) return;
    const id = stepLayer(all, curId, dir === 'next' ? 1 : -1);
    if (id && id !== curId) { routeOf(id, null); flash(all.find((x) => x.id === id)?.label ?? id); }
  }
  function flash(t: string) { note = t; clearTimeout(noteTimer); noteTimer = setTimeout(() => (note = null), 1100); }
  function toggleCompare() {
    if (cmpId) { routeOf(curId, null); return; }
    const other = stepLayer(all, curId, 1) !== curId ? stepLayer(all, curId, 1)! : stepLayer(all, curId, -1);
    if (other && other !== curId) { side = 'b'; routeOf(curId, other); }
  }
  function swap() { if (cmpId) routeOf(cmpId, curId); }
  function onKey(e: KeyboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName) || t.getAttribute('role') === 'slider')) return;
    if (e.key === 'Escape' && infoOpen) { infoOpen = false; return; }
    if (e.key === 'ArrowRight') flip('next');
    else if (e.key === 'ArrowLeft') flip('prev');
  }

  // Keep the current thumbnail in view.
  $effect(() => {
    const id = side === 'a' && cmpId ? curId : cmpId ?? curId, el = stripEl;
    if (!el) return;
    const t = el.querySelector<HTMLElement>(`[data-layer="${CSS.escape(id)}"]`);
    t?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  });

  // --- strokes ----------------------------------------------------------------------------
  function setPref(next: { on: boolean; opacity: number }) { pref = next; saveStrokePref(next); }
  async function markWrong(a: Correction) {
    if (!detail) return;
    await api.create(detail.manuscript, detail.page, correctionNote(a, detail.image.sha256));
  }
  let tileFail = $state<string | null>(null);
  $effect(() => { void curId; void cmpId; tileFail = null; });
</script>

<svelte:window onkeydown={onKey} />

<section class="fv" aria-label="Filters">
  {#if loadError}
    <p class="msg" role="alert">{loadError}</p>
  {:else if !detail || !original || !cur}
    <p class="msg" role="status">Loading page…</p>
  {:else}
    <div class="bar">
      <div class="row">
        <button type="button" class="b step" aria-label="Previous layer" disabled={!!cmp || all.indexOf(cur) <= 0} onclick={() => flip('prev')}>&lsaquo;</button>
        <div class="cur" aria-live="polite">
          {#if cmp}
            <b>{cur.label} <span class="vs">vs</span> {cmp.label}</b>
            <small>{groupLabel(cur.group)} / {groupLabel(cmp.group)}</small>
          {:else}
            <b>{cur.label}</b>
            <small>{groupLabel(cur.group)} · {all.indexOf(cur) + 1} of {all.length}</small>
          {/if}
        </div>
        <button type="button" class="b step" aria-label="Next layer" disabled={!!cmp || all.indexOf(cur) >= all.length - 1} onclick={() => flip('next')}>&rsaquo;</button>
        {#if !cur.original}
          <button type="button" class="b pin" class:on={pins.includes(cur.id)} aria-pressed={pins.includes(cur.id)} data-test="pin"
                  aria-label={pins.includes(cur.id) ? `Unpin ${cur.label}` : `Pin ${cur.label} as a favourite`} title="Pin as a favourite" onclick={() => pin(cur.id)}>{pins.includes(cur.id) ? '★' : '☆'}</button>
        {/if}
        <button type="button" class="b" aria-label="About this layer" aria-expanded={infoOpen} onclick={() => (infoOpen = !infoOpen)}>i</button>
      </div>
      <div class="row tools">
        <button type="button" class="chip" class:on={!!cmp} aria-pressed={!!cmp} disabled={all.length < 2} onclick={toggleCompare}>Compare</button>
        <button type="button" class="chip" class:on={pref.on && !!strokesMeta} aria-pressed={pref.on && !!strokesMeta} disabled={!strokesMeta}
                title={strokesMeta ? 'Show the traced strokes' : 'No traced strokes for this page'} onclick={() => setPref({ ...pref, on: !pref.on })}>Strokes</button>
        {#if pref.on && strokesMeta}
          <label class="op">Opacity<input type="range" min="0.05" max="1" step="0.05" value={pref.opacity} aria-label="Strokes opacity"
                                           oninput={(e) => setPref({ ...pref, opacity: Number(e.currentTarget.value) })} /></label>
        {/if}
        <span class="sp"></span>
        <button type="button" class="chip" onclick={() => ctl?.fit()}>Fit</button>
      </div>
      {#if cmp}
        <div class="row cmp" role="radiogroup" aria-label="Which side the thumbnails set">
          <button type="button" role="radio" aria-checked={side === 'a'} class="side" class:on={side === 'a'} onclick={() => (side = 'a')}><i>A</i> {cur.label}</button>
          <button type="button" class="b swap" aria-label="Swap A and B" onclick={swap}>&#8644;</button>
          <button type="button" role="radio" aria-checked={side === 'b'} class="side" class:on={side === 'b'} onclick={() => (side = 'b')}><i>B</i> {cmp.label}</button>
        </div>
      {/if}
    </div>

    <div class="main">
      <div class="stagebox">
        <FilterCanvas {m} {p} imageW={detail.image.width} imageH={detail.image.height} baseA={cur.base} baseB={cmp?.base ?? null} bind:frac
                      labelA={cur.label} labelB={cmp?.label ?? ''} {metas} {prefs} bind:ctl onSwipe={flip} onMarkWrong={markWrong}
                      onError={(b) => (tileFail = b)} />
        {#if note}<div class="flash" role="status">{note}</div>{/if}
        {#if tileFail}<p class="banner bad" role="alert">This layer could not be loaded. Pick another one{ls.status === 'ready' ? '' : ' or wait for the render to finish'}.</p>{/if}
        {#if waiting}
          <div class="banner" role="status">
            <b>Rendering the filters for this page</b>
            <span>{asked ? 'The first view of a page starts the render and it takes a few minutes.' : 'Asking the server…'} Elapsed {Math.floor(elapsed / 60)}:{String(elapsed % 60).padStart(2, '0')}. Checking every 5 seconds; the original is shown meanwhile.</span>
            <progress aria-label="Render in progress"></progress>
          </div>
        {:else if netError}
          <div class="banner bad" role="alert"><b>Could not reach the filter service</b><span>{netError}</span><button type="button" onclick={retry}>Try again</button></div>
        {:else if ls.status === 'failed'}
          <div class="banner bad" role="alert"><b>The filter render failed</b><span>{ls.error ?? 'No reason was given.'}</span><button type="button" onclick={retry}>Render again</button></div>
        {:else if ls.status === 'disabled'}
          <div class="banner" role="status"><b>Filters are turned off on this server</b><span>Only the original image is available.</span></div>
        {/if}
        {#if infoOpen}
          <div class="scrim" role="presentation" onclick={() => (infoOpen = false)}></div>
          <div class="sheet" role="dialog" aria-label="Layer information" tabindex="-1">
            <div class="sh"><b>{cmp ? 'About these layers' : 'About this layer'}</b><button type="button" class="b" aria-label="Close" onclick={() => (infoOpen = false)}>&times;</button></div>
            {#each cmp ? [cur, cmp] : [cur] as x (x.id)}
              <h3>{x.label} <small>{groupLabel(x.group)} · {x.id}</small></h3>
              <p class="text">{x.info || 'No description for this layer.'}</p>
            {/each}
            {#if ls.version}<p class="ver">Filter set {ls.version}</p>{/if}
          </div>
        {/if}
      </div>

      <nav class="strip" aria-label="Layers" bind:this={stripEl}>
        {#each blocks as g (g.group)}
          <div class="grp" role="group" aria-label={g.label}>
            <h2>{g.label}</h2>
            <div class="items">
              {#each g.layers as x (x.id)}
                {@const isA = x.id === curId}
                {@const isB = x.id === cmpId}
                <button type="button" class="th" class:on={isA && !cmp || (cmp && ((side === 'a' && isA) || (side === 'b' && isB)))} class:other={cmp && (isA || isB)} data-layer={x.id}
                        aria-current={isA || isB ? 'true' : undefined} aria-label={`${x.label}, ${g.label}`} onclick={() => show(x.id)}>
                  <span class="img"><LayerThumb base={x.base} />{#if cmp && (isA || isB)}<i class="ab">{isA ? 'A' : 'B'}</i>{/if}</span>
                  <span class="lb">{x.label}</span>
                </button>
              {/each}
            </div>
          </div>
        {/each}
        {#if waiting}<p class="more">More filters appear here when the render finishes.</p>{/if}
        {#if ls.status === 'ready' && ls.partial}
          <div class="more rest">
            {#if ls.running}
              <span role="status">Rendering the other filters… {Math.floor(elapsed / 60)}:{String(elapsed % 60).padStart(2, '0')}</span>
            {:else}
              <button type="button" class="chip" data-test="render-rest" onclick={renderRest}>More filters</button>
              <span>These are the pre-rendered ones; the others render in about a minute.</span>
            {/if}
          </div>
        {/if}
      </nav>
    </div>
  {/if}
</section>

<style>
  .fv { position: absolute; inset: 0; display: flex; flex-direction: column; min-height: 0; background: var(--bg); color: var(--text); }
  .msg { margin: 24px 16px; color: var(--muted); }
  .bar { flex: none; display: grid; gap: 4px; padding: 6px 8px; background: var(--panel); border-bottom: 1px solid var(--line); }
  .row { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .b { width: 44px; height: 44px; flex: none; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 1.3rem; cursor: pointer; }
  .b:disabled { opacity: 0.35; cursor: default; }
  .cur { flex: 1; min-width: 0; display: grid; text-align: center; line-height: 1.2; }
  .cur b { font-size: 1rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cur small { color: var(--muted); font-size: 0.78rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .vs { color: var(--muted); font-weight: 400; }
  .tools { flex-wrap: wrap; }
  .sp { flex: 1; }
  .chip { min-height: 40px; padding: 0 14px; border-radius: 20px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.88rem; cursor: pointer; }
  .chip.on { background: var(--accent); border-color: var(--accent); color: var(--on-accent); font-weight: 700; }
  .chip:disabled { opacity: 0.4; cursor: default; }
  .op { display: flex; align-items: center; gap: 6px; font-size: 0.8rem; color: var(--muted); }
  .op input { width: 96px; accent-color: var(--accent); min-height: 32px; }
  .cmp { gap: 4px; }
  .side { flex: 1; min-width: 0; min-height: 44px; display: flex; align-items: center; gap: 6px; padding: 0 10px; border-radius: 10px; border: 2px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.85rem; cursor: pointer; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .side.on { border-color: var(--accent); }
  .side i, .ab { font-style: normal; font-weight: 800; background: var(--accent); color: var(--on-accent); border-radius: 6px; padding: 0 6px; }
  .swap { width: 44px; font-size: 1.1rem; }

  .main { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .stagebox { position: relative; flex: 1; min-height: 0; }
  .strip { flex: none; display: flex; gap: 10px; overflow-x: auto; overflow-y: hidden; padding: 6px 8px calc(8px + env(safe-area-inset-bottom)); background: var(--panel); border-top: 1px solid var(--line); scroll-snap-type: x proximity; overscroll-behavior-x: contain; }
  .grp { flex: none; display: flex; flex-direction: column; gap: 4px; padding-left: 8px; border-left: 2px solid var(--line); }
  .grp:first-child { border-left: 0; padding-left: 0; }
  h2 { margin: 0; font-size: 0.72rem; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); position: sticky; left: 0; }
  .items { display: flex; gap: 6px; }
  .th { scroll-snap-align: start; width: 72px; padding: 3px; display: grid; gap: 3px; border-radius: 10px; border: 2px solid transparent; background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; }
  .th.other { border-color: var(--muted); }
  .th.on { border-color: var(--accent); }
  .img { position: relative; display: block; height: 86px; }
  .ab { position: absolute; top: 2px; left: 2px; font-size: 0.7rem; }
  .lb { font-size: 0.7rem; line-height: 1.15; text-align: center; overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; height: 2.3em; }
  .more { align-self: center; margin: 0 8px; color: var(--muted); font-size: 0.8rem; flex: none; max-width: 180px; }
  .rest { display: grid; gap: 4px; justify-items: start; }
  .rest .chip { min-height: 44px; }
  .b.pin { font-size: 1.15rem; }
  .b.pin.on { color: var(--accent); border-color: var(--accent); }

  .flash { position: absolute; z-index: 5; left: 50%; bottom: 14px; transform: translateX(-50%); background: rgba(0, 0, 0, 0.75); color: #fff; padding: 6px 14px; border-radius: 16px; font-size: 0.9rem; font-weight: 700; pointer-events: none; white-space: nowrap; max-width: 90%; overflow: hidden; text-overflow: ellipsis; }
  .banner { position: absolute; z-index: 6; left: 50%; top: 8px; transform: translateX(-50%); width: min(calc(100% - 16px), 460px); box-sizing: border-box; margin: 0; display: grid; gap: 6px; background: var(--panel); color: var(--text); border: 2px solid var(--accent); border-radius: 12px; padding: 10px 12px; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.6); font-size: 0.85rem; }
  .banner.bad { border-color: #e0644f; }
  .banner span { color: var(--muted); }
  .banner button { justify-self: start; min-height: 40px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--accent); background: var(--accent); color: var(--on-accent); font-weight: 700; cursor: pointer; }
  progress { width: 100%; height: 8px; accent-color: var(--accent); }
  .scrim { position: absolute; inset: 0; z-index: 7; background: rgba(0, 0, 0, 0.45); }
  .sheet { position: absolute; z-index: 8; left: 0; right: 0; bottom: 0; max-height: 70%; overflow-y: auto; background: var(--panel); border-top: 1px solid var(--line); border-radius: 16px 16px 0 0; padding: 8px 14px 14px; box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.5); }
  .sh { display: flex; align-items: center; justify-content: space-between; }
  .sheet h3 { margin: 8px 0 2px; font-size: 1rem; }
  .sheet h3 small { color: var(--muted); font-weight: 400; font-size: 0.75rem; }
  .text { margin: 0 0 4px; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 0.9rem; }
  .ver { margin: 8px 0 0; color: var(--muted); font-size: 0.75rem; }
  button:focus-visible, input:focus-visible, nav:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }

  /* Near-square and desktop: the layers become a column beside the image. */
  @media (min-width: 700px) {
    .main { flex-direction: row-reverse; }
    .strip { flex-direction: column; width: 188px; overflow-x: hidden; overflow-y: auto; border-top: 0; border-right: 1px solid var(--line); padding: 8px; scroll-snap-type: none; }
    .grp { padding-left: 0; border-left: 0; border-top: 2px solid var(--line); padding-top: 6px; }
    .grp:first-child { border-top: 0; padding-top: 0; }
    .items { flex-wrap: wrap; }
    .th { width: calc(50% - 3px); box-sizing: border-box; }
    .img { height: 96px; }
    .more { max-width: none; margin: 8px 0; }
    .sheet { left: auto; right: 12px; bottom: 12px; width: min(380px, calc(100% - 24px)); border-radius: 14px; border: 1px solid var(--line); }
  }
  @media (min-width: 1100px) { .strip { width: 230px; } }
  @media (prefers-reduced-motion: reduce) { * { scroll-behavior: auto; } }
</style>
