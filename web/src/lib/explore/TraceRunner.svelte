<script lang="ts">
  /**
   * Trace it: draw the pen strokes you see with a finger on a zoomed crop of the page. One finger down and up is
   * one stroke. Two fingers pan and zoom; "Move" lets a mouse or one finger pan instead. Points are kept in page
   * pixels. A tracing is saved as ground truth for a stroke tracer; nothing about any answer is shown.
   */
  import { api, ApiError } from '../api';
  import { saveTrace } from './api';
  import { KIND_ICON, KIND_LABEL } from './explain';
  import { pickScale, tilesFor, type Tile } from './tiles';
  import { clampToBox, clampView, farEnough, fitSize, maskPaths, strokePath, submissionBody, zoomAbout, type Box, type Stroke, type XY } from './trace';
  import type { Task } from './types';

  let { m, task, onSaved, onNext, onBack }: {
    m: string; task: Task; onSaved: () => void; onNext: (() => void) | null; onBack: () => void;
  } = $props();

  const t = $derived(task.data);
  const box = $derived((t.trace?.box ?? [0, 0, 1, 1]) as Box);
  const bw = $derived(box[2] - box[0]);
  const bh = $derived(box[3] - box[1]);

  let size = $state<{ W: number; H: number } | null>(null);
  let failed = $state(false);
  let wrapW = $state(360);
  let vh = $state(800);
  let dim = $state(true);
  let svg = $state<SVGSVGElement | null>(null);

  let strokes = $state<Stroke[]>([]);
  let sureNext = $state(false);
  let note = $state('');
  let mode = $state<'draw' | 'move'>('draw');
  let view = $state({ s: 1, x: 0, y: 0 });
  let saving = $state(false);
  let error = $state<string | null>(null);
  let phase = $state<'draw' | 'saved'>('draw');
  let queued = $state(false);
  let skippedSaved = $state(false);

  $effect(() => {
    task.key;
    strokes = []; note = ''; sureNext = false; view = { s: 1, x: 0, y: 0 }; error = null; phase = 'draw'; queued = false; skippedSaved = false; live = null;
  });
  $effect(() => {
    const page = t.region.page;
    size = null; failed = false;
    api.page(m, page).then((d) => (size = { W: d.image.width, H: d.image.height }), () => (failed = true));
  });

  const fit = $derived(fitSize(wrapW, vh, bw, bh));
  const stageW = $derived(fit.w);
  const stageH = $derived(fit.h);
  const owned = $derived(t.trace?.owned ?? null);
  const veil = $derived(owned && dim ? maskPaths(owned.strokes) : null);
  // Screen pixels per page pixel at the current zoom, and its inverse (for stroke widths and spacing).
  const ppp = $derived((stageW / bw) * view.s);
  const dpr = typeof devicePixelRatio === 'number' ? Math.min(devicePixelRatio, 3) : 1;
  const tiles = $derived<Tile[]>(size ? tilesFor(`/iiif/${encodeURIComponent(m)}/${encodeURIComponent(t.region.page)}`, size.W, size.H, t.region, pickScale(bw, stageW * view.s * dpr)) : []);
  const lw = $derived(2 / ppp); // 2 screen pixels, in page pixels
  const dot = $derived(4.5 / ppp);

  // ---- pointers -----------------------------------------------------------------------------------
  const down = new Map<number, { x: number; y: number }>();
  let live = $state<number | null>(null);   // index of the stroke being drawn
  let gesture: { d: number; cx: number; cy: number } | null = null;
  let panFrom: { x: number; y: number } | null = null;

  function toPage(cx: number, cy: number): XY | null {
    const ctm = svg?.getScreenCTM();
    if (!ctm) return null;
    const p = new DOMPoint(cx, cy).matrixTransform(ctm.inverse());
    return clampToBox([p.x, p.y], box);
  }
  const stageXY = (e: PointerEvent, el: HTMLElement) => { const r = el.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };

  function endStroke() {
    if (live !== null && strokes[live]?.pts.length === 1) { /* a dot is a valid tiny stroke */ }
    live = null;
  }
  function onDown(e: PointerEvent) {
    if (phase !== 'draw' || e.button > 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture?.(e.pointerId);
    down.set(e.pointerId, stageXY(e, el));
    if (down.size >= 2) {
      // A second finger: pan/zoom. A stroke that has barely started was a finger landing, so drop it.
      if (live !== null && strokes[live].pts.length < 4) strokes = strokes.filter((_, i) => i !== live);
      live = null; panFrom = null;
      const [a, b] = [...down.values()];
      gesture = { d: Math.hypot(a.x - b.x, a.y - b.y), cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2 };
      return;
    }
    if (mode === 'move') { panFrom = stageXY(e, el); return; }
    const p = toPage(e.clientX, e.clientY);
    if (!p) return;
    strokes = [...strokes, { pts: [p], sure: sureNext }];
    live = strokes.length - 1;
  }
  function onMove(e: PointerEvent) {
    if (!down.has(e.pointerId)) return;
    const el = e.currentTarget as HTMLElement;
    down.set(e.pointerId, stageXY(e, el));
    if (down.size >= 2 && gesture) {
      const [a, b] = [...down.values()];
      const d = Math.hypot(a.x - b.x, a.y - b.y), cx = (a.x + b.x) / 2, cy = (a.y + b.y) / 2;
      let v = zoomAbout(view, gesture.d > 0 ? d / gesture.d : 1, cx, cy, stageW, stageH);
      v = clampView({ ...v, x: v.x + (cx - gesture.cx), y: v.y + (cy - gesture.cy) }, stageW, stageH);
      view = v; gesture = { d, cx, cy };
      return;
    }
    if (panFrom) {
      const c = stageXY(e, el);
      view = clampView({ ...view, x: view.x + c.x - panFrom.x, y: view.y + c.y - panFrom.y }, stageW, stageH);
      panFrom = c;
      return;
    }
    if (live === null) return;
    // Coalesced events keep a fast stroke smooth.
    const evs = e.getCoalescedEvents?.() ?? [];
    const list = evs.length ? evs : [e];
    const s = strokes[live];
    for (const ev of list) {
      const p = toPage(ev.clientX, ev.clientY);
      if (p && farEnough(s.pts[s.pts.length - 1], p, 1 / ppp)) s.pts.push(p);
    }
  }
  function onUp(e: PointerEvent) {
    down.delete(e.pointerId);
    if (down.size < 2) gesture = null;
    if (down.size === 0) { panFrom = null; endStroke(); }
  }

  function undo() { strokes = strokes.slice(0, -1); }
  function clear() { strokes = []; }
  function zoomBy(k: number) { view = zoomAbout(view, k, stageW / 2, stageH / 2, stageW, stageH); }
  const toggleSure = (i: number) => (strokes[i].sure = !strokes[i].sure);

  async function save(skipped: boolean) {
    if (saving) return;
    saving = true; error = null; queued = false;
    try {
      const body = submissionBody(task.key, strokes, { note, skipped, viewport: { w: innerWidth, h: innerHeight } });
      queued = (await saveTrace(m, body)) === null;
      skippedSaved = skipped;
      phase = 'saved';
      onSaved();
    } catch (e) {
      error = e instanceof ApiError ? e.message : 'Could not save. Check the connection and try again.';
    } finally { saving = false; }
  }
  const pathsD = $derived(strokes.map((s) => strokePath(s.pts)));
</script>

<svelte:window bind:innerHeight={vh} />

<article class="runner">
  <button type="button" class="back" onclick={onBack}>‹ All investigations</button>
  <header>
    <span class="kind"><span aria-hidden="true">{KIND_ICON.trace}</span> {KIND_LABEL.trace}</span>
    <span class="page">page {t.region.page}</span>
  </header>
  <h2>Trace the pen strokes</h2>
  {#if t.trace?.hint}<p class="prompt">{t.trace.hint}</p>{/if}

  {#if phase === 'draw'}
    <div class="wrap" bind:clientWidth={wrapW}>
    <div class="stage" style:width={`${stageW}px`} style:height={`${stageH}px`} class:move={mode === 'move'}
         onpointerdown={onDown} onpointermove={onMove} onpointerup={onUp} onpointercancel={onUp} role="application"
         aria-label="Page crop: draw each pen stroke with one finger, lifting between strokes. Two fingers pan and zoom.">
      {#if failed}
        <p class="msg">This page could not be loaded.</p>
      {:else if size}
        <div class="layer" style:transform={`translate(${view.x}px, ${view.y}px) scale(${view.s})`}>
          <svg bind:this={svg} viewBox={`${box[0]} ${box[1]} ${bw} ${bh}`} width={stageW} height={stageH} preserveAspectRatio="none">
            {#each tiles as tl (tl.url)}<image href={tl.url} x={tl.x} y={tl.y} width={tl.w} height={tl.h} preserveAspectRatio="none" />{/each}
            {#if veil}
              <!-- Light veil over the whole crop except the owned line's ink (+6 px), so neighbours stay visible but dim. -->
              <mask id="owned-mask" maskUnits="userSpaceOnUse" x={box[0]} y={box[1]} width={bw} height={bh}>
                <rect x={box[0]} y={box[1]} width={bw} height={bh} fill="#fff" />
                {#each veil as v}<path d={v.d} stroke="#000" stroke-width={v.w} fill="none" stroke-linecap="round" stroke-linejoin="round" />{/each}
              </mask>
              <rect class="veil" x={box[0]} y={box[1]} width={bw} height={bh} mask="url(#owned-mask)" />
            {/if}
            {#each pathsD as d, i}
              <path {d} class="ink" class:sure={strokes[i].sure} stroke-width={lw} />
              {#if strokes[i].pts.length}
                <circle class="start" cx={strokes[i].pts[0][0]} cy={strokes[i].pts[0][1]} r={dot} />
                {#if strokes[i].sure && strokes[i].pts.length > 1}<circle class="end" cx={strokes[i].pts[strokes[i].pts.length - 1][0]} cy={strokes[i].pts[strokes[i].pts.length - 1][1]} r={dot} />{/if}
              {/if}
            {/each}
          </svg>
        </div>
      {:else}<div class="ph" aria-hidden="true"></div>{/if}
    </div>
    </div>
    {#if owned}<label class="sure"><input type="checkbox" bind:checked={dim} /> Dim other lines (this line's ink stays clear)</label>{/if}

    <div class="bar" role="group" aria-label="Drawing tools">
      <button type="button" class="ghost" disabled={!strokes.length} onclick={undo}>Undo stroke</button>
      <button type="button" class="ghost" disabled={!strokes.length} onclick={clear}>Clear</button>
      <button type="button" class="ghost" aria-pressed={mode === 'move'} class:on={mode === 'move'} onclick={() => (mode = mode === 'move' ? 'draw' : 'move')}>{mode === 'move' ? 'Moving' : 'Move'}</button>
      <button type="button" class="ghost" aria-label="Zoom out" disabled={view.s <= 1} onclick={() => zoomBy(1 / 1.6)}>−</button>
      <button type="button" class="ghost" aria-label="Zoom in" onclick={() => zoomBy(1.6)}>+</button>
    </div>
    <label class="sure"><input type="checkbox" bind:checked={sureNext} /> I'm sure of the direction of the strokes I draw next (the order I draw them in is the pen direction)</label>

    <p class="tally"><b>{strokes.length}</b> stroke{strokes.length === 1 ? '' : 's'} drawn</p>
    {#if strokes.length}
      <ul class="list" aria-label="Your strokes">
        {#each strokes as s, i}
          <li><span class="sw" class:sure={s.sure} aria-hidden="true"></span> stroke {i + 1} · {s.pts.length} point{s.pts.length === 1 ? '' : 's'}
            <button type="button" class="chip" class:on={s.sure} aria-pressed={s.sure} onclick={() => toggleSure(i)}>{s.sure ? 'direction: sure' : 'direction: not sure'}</button></li>
        {/each}
      </ul>
    {/if}
    <label class="why-box">Note (optional)<textarea rows="2" bind:value={note} maxlength="2000" placeholder="Anything odd about this crop?"></textarea></label>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <button type="button" class="primary wide save" disabled={!strokes.length || saving} onclick={() => save(false)}>{saving ? 'Saving…' : 'Submit tracing'}</button>
    <button type="button" class="ghost wide" disabled={saving} onclick={() => save(true)}>Can't see it / skip</button>
    <details class="whyd"><summary>What we're trying to learn</summary><p class="why">{t.why}</p></details>
    <p class="fine">Saved as ground truth for the stroke tracer, under your name. Every submission is kept.</p>
  {:else}
    {#if queued}<p class="queued" role="status">You're offline: your tracing is kept on this device and will be sent when the connection is back.</p>{/if}
    <p class="done" role="status">{skippedSaved ? 'Skipped. Thank you.' : `Saved ${strokes.length} stroke${strokes.length === 1 ? '' : 's'}. Thank you.`}</p>
    <div class="row end">
      <button type="button" class="ghost" onclick={() => { phase = 'draw'; strokes = []; note = ''; }}>Trace this again</button>
      {#if onNext}<button type="button" class="primary" onclick={onNext}>Next investigation ›</button>{/if}
    </div>
  {/if}
</article>

<style>
  .runner { display: grid; gap: 12px; max-width: 760px; margin: 0 auto; }
  .back { justify-self: start; min-height: 44px; padding: 0 4px; border: 0; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  header { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .kind { font-size: 0.8rem; font-weight: 700; padding: 4px 10px; border-radius: 999px; background: var(--panel-2); border: 1px solid var(--line); }
  .page { color: var(--muted); font-size: 0.85rem; }
  h2 { margin: 0; font-size: 1.3rem; line-height: 1.25; }
  .why { margin: 0; font-size: 1.02rem; line-height: 1.5; padding: 10px 12px; border-left: 3px solid var(--accent); background: var(--panel); border-radius: 0 10px 10px 0; }
  .whyd summary { min-height: 44px; display: flex; align-items: center; color: var(--muted); cursor: pointer; }
  .prompt { margin: 0; font-weight: 600; }
  h2 { font-size: 1.1rem; }
  .wrap { width: 100%; }
  .veil { fill: #fff; fill-opacity: 0.55; pointer-events: none; }
  .stage { position: relative; margin: 0 auto; overflow: hidden; background: var(--x-sunk, #000); border-radius: 14px; touch-action: none; user-select: none; -webkit-user-select: none; cursor: crosshair; overscroll-behavior: contain; }
  .stage.move { cursor: grab; }
  .layer { position: absolute; left: 0; top: 0; transform-origin: 0 0; will-change: transform; }
  svg { display: block; touch-action: none; }
  .ink { fill: none; stroke: #ff2fd0; stroke-linecap: round; stroke-linejoin: round; }
  .ink.sure { stroke: #19e6ff; }
  .start { fill: #3dff6b; stroke: #000; stroke-width: 0; opacity: 0.9; }
  .end { fill: #ff3d3d; opacity: 0.9; }
  .ph { width: 100%; height: 100%; background: linear-gradient(90deg, transparent, rgba(255,255,255,.04), transparent); }
  .msg { padding: 24px; color: var(--muted); margin: 0; }
  .bar { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 6px; }
  .bar button { padding: 0 6px; }
  button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .sure { display: flex; gap: 10px; align-items: flex-start; color: var(--muted); font-size: 0.9rem; line-height: 1.4; min-height: 44px; }
  .sure input { width: 24px; height: 24px; flex: none; margin: 0; }
  .tally { margin: 0; font-size: 1.05rem; }
  .tally b { font-size: 1.5rem; }
  .list { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; font-size: 0.9rem; color: var(--muted); }
  .list li { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .sw.sure { background: #19e6ff; }
  .sw { width: 14px; height: 4px; background: #ff2fd0; border-radius: 2px; }
  .chip { min-height: 40px; padding: 0 12px; border-radius: 999px; border: 1px dashed var(--line); background: transparent; color: var(--text); font: inherit; font-size: 0.85rem; cursor: pointer; }
  .chip.on { background: #19e6ff; color: #04202a; border: 1px solid #19e6ff; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .row.end { justify-content: flex-end; }
  .fine { margin: 0; color: var(--muted); font-size: 0.8rem; }
  button.primary, button.ghost { min-height: 48px; padding: 0 18px; border-radius: 12px; font: inherit; font-weight: 700; cursor: pointer; }
  button.primary { background: var(--accent); color: var(--on-accent); border: 1px solid var(--accent); }
  button.ghost { background: var(--panel-2); color: var(--text); border: 1px solid var(--line); font-weight: 600; }
  button:disabled { opacity: 0.4; cursor: default; }
  .wide { width: 100%; }
  .save { min-height: 56px; font-size: 1.05rem; }
  .why-box { display: grid; gap: 4px; color: var(--muted); font-size: 0.9rem; }
  textarea { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 10px; min-height: 48px; box-sizing: border-box; width: 100%; }
  .err { margin: 0; color: #ffb4a8; }
  .queued { margin: 0; padding: 10px 12px; border-radius: 10px; background: var(--panel-2); border: 1px solid var(--accent); }
  .done { margin: 0; font-size: 1.1rem; font-weight: 700; }
  button:focus-visible, textarea:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
