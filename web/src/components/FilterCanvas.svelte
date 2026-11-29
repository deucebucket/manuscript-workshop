<script lang="ts">
  // One OpenSeadragon viewer for every layer, so pan and zoom are a single transform. Layer A is the bottom
  // image; in compare mode layer B sits on top of it, clipped to the part right of the divider. The strokes
  // overlay is an ordinary overlay above both. Layers are swapped by adding the new images before removing
  // the old ones, so the view never goes blank and the strokes overlay always has an image to size from.
  import OpenSeadragon from 'openseadragon';
  import { onMount } from 'svelte';
  import OverlayLayers from './OverlayLayers.svelte';
  import type { Pt } from '../lib/coords';
  import { atFitZoom, classifySwipe, clampDivider, dividerFromPointer, splitClip } from '../lib/layers';
  import type { Correction, OverlayMeta, OverlayPref } from '../lib/overlay';

  let { m, p, imageW, imageH, baseA, baseB = null, frac = $bindable(0.5), labelA = '', labelB = '', metas = [], prefs = {},
        onSwipe = () => {}, onError = () => {}, onMarkWrong, ctl = $bindable(null) }: {
    m: string; p: string; imageW: number; imageH: number; baseA: string; baseB?: string | null; frac?: number;
    labelA?: string; labelB?: string; metas?: OverlayMeta[]; prefs?: Record<string, OverlayPref>;
    onSwipe?: (dir: 'next' | 'prev') => void; onError?: (base: string) => void;
    onMarkWrong: (a: Correction) => Promise<void>;
    ctl?: { fit: () => void; zoomBy: (k: number) => void } | null;
  } = $props();

  let host: HTMLDivElement;
  let wrap: HTMLDivElement;
  let viewer: any = $state.raw(null);
  let busy = $state(true);
  let fitNow = $state(true);
  let live = true;

  interface Ent { url: string; item: any }
  let ents: Ent[] = [];
  const pending = new Map<string, Promise<Ent | null>>();
  let gen = 0;
  const reduced = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  const info = (base: string) => `${base}/info.json`;

  function load(v: any, base: string): Promise<Ent | null> {
    const have = ents.find((e) => e.url === base);
    if (have) return Promise.resolve(have);
    const going = pending.get(base);
    if (going) return going;
    const pr = new Promise<Ent | null>((res) => {
      v.addTiledImage({
        tileSource: info(base),
        success: (ev: any) => { const e = { url: base, item: ev.item }; if (live) ents.push(e); else try { v.world.removeItem(ev.item); } catch { /* gone */ } res(e); },
        error: () => res(null),
      });
    }).finally(() => pending.delete(base));
    pending.set(base, pr);
    return pr;
  }

  function loaded(item: any): Promise<void> {
    return new Promise((res) => {
      if (item.getFullyLoaded()) return res();
      const t = setTimeout(done, 2500);
      function done() { clearTimeout(t); try { item.removeHandler('fully-loaded-change', h); } catch { /* gone */ } res(); }
      const h = (e: any) => { if (e.fullyLoaded) done(); };
      item.addHandler('fully-loaded-change', h);
    });
  }

  async function apply(want: string[]) {
    const v = viewer;
    if (!v) return;
    const my = ++gen;
    busy = true;
    lastClip = '';
    const got = await Promise.all(want.map((u) => load(v, u)));
    if (my !== gen || !live) return;
    const bad = got.findIndex((g) => !g);
    if (bad >= 0) { busy = false; onError(want[bad]); return; }
    // New images go on top, A then B, so the final order is [A, B].
    for (const g of got as Ent[]) v.world.setItemIndex(g.item, v.world.getItemCount() - 1);
    updateClip();
    await Promise.all((got as Ent[]).map((g) => loaded(g.item)));
    if (my !== gen || !live) return;
    for (const e of [...ents]) {
      if (want.includes(e.url)) continue;
      try { v.world.removeItem(e.item); } catch { /* gone */ }
      ents = ents.filter((x) => x !== e);
    }
    updateClip();
    busy = false;
  }

  function updateClip() {
    const v = viewer;
    if (!v || !baseB) return;
    const a = ents.find((e) => e.url === baseA), b = ents.find((e) => e.url === baseB);
    if (!a || !b) return;
    const vp = v.viewport.getBounds(true), ib = a.item.getBounds(true);
    const c = splitClip(frac, { left: vp.x, width: vp.width }, { left: ib.x, width: ib.width }, imageW, imageH);
    // Only touch the image when the clip really changed: setting it raises viewer events that call back here.
    const key = c ? `${b.url}|${c.x.toFixed(1)}|${c.w.toFixed(1)}` : `${b.url}|none`;
    if (key === lastClip) return;
    lastClip = key;
    if (!c) { b.item.setOpacity(0); return; }
    b.item.setOpacity(1);
    b.item.setClip(new OpenSeadragon.Rect(c.x, c.y, c.w, c.h));
  }
  let lastClip = '';

  function noClip() {
    lastClip = '';
    for (const e of ents) { try { e.item.setClip(null); e.item.setOpacity(1); } catch { /* gone */ } }
  }

  $effect(() => {
    const want = baseB && baseB !== baseA ? [baseA, baseB] : [baseA];
    if (!viewer) return;
    if (want.length === 1) noClip();
    apply(want);
  });
  $effect(() => { void frac; if (baseB) updateClip(); });

  function wireSwipe(v: any) {
    const el: HTMLElement = v.canvas;
    const active = new Map<number, { x: number; y: number; t: number }>();
    let candidate: { x: number; y: number; t: number } | null = null;
    el.addEventListener('pointerdown', (e) => {
      if (e.pointerType === 'mouse') return;
      active.set(e.pointerId, { x: e.clientX, y: e.clientY, t: performance.now() });
      candidate = active.size === 1 && fitNow && !baseB ? active.get(e.pointerId)! : null;
    });
    const end = (e: PointerEvent) => {
      const d = active.get(e.pointerId);
      active.delete(e.pointerId);
      if (!d || d !== candidate) return;
      candidate = null;
      const dir = classifySwipe(e.clientX - d.x, e.clientY - d.y, performance.now() - d.t);
      if (dir) onSwipe(dir);
    };
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', (e) => { active.delete(e.pointerId); candidate = null; });
  }

  function syncFit() {
    const v = viewer;
    if (!v) return;
    const fit = atFitZoom(v.viewport.getZoom(true), v.viewport.getHomeZoom());
    if (fit !== fitNow) fitNow = fit;
    // At the fitted size a one-finger drag is left to the swipe; zoomed in it pans.
    v.gestureSettingsByDeviceType('touch').dragToPan = !fit || !!baseB;
  }
  $effect(() => { void baseB; void fitNow; syncFit(); });

  onMount(() => {
    const v = OpenSeadragon({
      element: host,
      showNavigationControl: false,
      showNavigator: false,
      gestureSettingsTouch: { clickToZoom: false, pinchToZoom: true, dblClickToZoom: true, flickEnabled: true },
      gestureSettingsMouse: { clickToZoom: false },
      animationTime: reduced() ? 0 : 0.6,
      visibilityRatio: 0.5,
      minZoomImageRatio: 0.8,
      maxZoomPixelRatio: 3,
      immediateRender: false,
      // The 2D canvas drawer clips and blends two layers exactly and cannot lose a GPU context.
      drawer: 'canvas',
    });
    const handler = () => { updateClip(); syncFit(); };
    v.addHandler('viewport-change', handler);
    v.addHandler('resize', handler);
    wireSwipe(v);
    ctl = {
      fit: () => v.viewport.goHome(reduced()),
      zoomBy: (k: number) => { v.viewport.zoomBy(k); v.viewport.applyConstraints(); },
    };
    // The first image decides the frame; the strokes overlay waits for it.
    load(v, baseA).then((e) => {
      if (!e) { onError(baseA); busy = false; return; }
      v.viewport.goHome(true);
      viewer = v;
    });
    return () => { live = false; gen++; ctl = null; try { v.destroy(); } catch { /* gone */ } ents = []; };
  });

  // Divider drag.
  let dragging = $state(false);
  function down(e: PointerEvent) { (e.currentTarget as Element).setPointerCapture(e.pointerId); dragging = true; move(e); }
  function move(e: PointerEvent) {
    if (!dragging) return;
    const r = wrap.getBoundingClientRect();
    frac = dividerFromPointer(e.clientX, r.left, r.width);
  }
  function up() { dragging = false; }
  function key(e: KeyboardEvent) {
    const k = e.key === 'ArrowLeft' ? -0.02 : e.key === 'ArrowRight' ? 0.02 : e.key === 'Home' ? -1 : e.key === 'End' ? 1 : 0;
    if (!k) return;
    e.preventDefault(); e.stopPropagation();
    frac = clampDivider(Math.abs(k) === 1 ? (k < 0 ? 0 : 1) : frac + k);
  }
</script>

<div class="cv" bind:this={wrap}>
  <div class="osd" bind:this={host} class:busy></div>
  {#if viewer}
    <OverlayLayers {viewer} {imageW} {imageH} {m} {p} {metas} {prefs} {onMarkWrong} />
  {/if}
  {#if baseB}
    <span class="tag a" style:max-width={`calc(${frac * 100}% - 12px)`}>A · {labelA}</span>
    <span class="tag b" style:max-width={`calc(${(1 - frac) * 100}% - 12px)`}>B · {labelB}</span>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="divider" class:drag={dragging} style:left={`${frac * 100}%`} role="slider" tabindex="0" aria-label="Divider between layer A and layer B"
         aria-orientation="horizontal" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(frac * 100)}
         onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onkeydown={key}>
      <span class="line"></span><span class="grip" aria-hidden="true">&#x25C0;&#x25B6;</span>
    </div>
  {/if}
  {#if busy}<span class="spin" role="status" aria-label="Loading layer"></span>{/if}
</div>

<style>
  .cv { position: relative; width: 100%; height: 100%; overflow: hidden; background: #000; touch-action: none; }
  .osd { position: absolute; inset: 0; }
  .tag { position: absolute; top: 8px; z-index: 3; background: rgba(0, 0, 0, 0.62); color: #fff; font-size: 0.78rem; font-weight: 700; padding: 3px 8px; border-radius: 8px; pointer-events: none; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; box-sizing: border-box; }
  .tag.a { left: 8px; }
  .tag.b { right: 8px; }
  .divider { position: absolute; top: 0; bottom: 0; z-index: 3; width: 56px; margin-left: -28px; cursor: ew-resize; touch-action: none; display: grid; place-items: center; outline: none; }
  .line { position: absolute; top: 0; bottom: 0; left: 50%; width: 3px; margin-left: -1.5px; background: #fff; box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.55), 0 0 8px rgba(0, 0, 0, 0.6); }
  .grip { position: relative; width: 48px; height: 48px; border-radius: 50%; background: var(--accent); color: var(--on-accent); display: grid; place-items: center; font-size: 0.75rem; letter-spacing: -2px; border: 2px solid #fff; box-shadow: 0 2px 10px rgba(0, 0, 0, 0.6); }
  .divider.drag .grip, .divider:focus-visible .grip { box-shadow: 0 0 0 4px var(--focus), 0 2px 10px rgba(0, 0, 0, 0.6); }
  .spin { position: absolute; z-index: 4; right: 10px; bottom: 10px; width: 22px; height: 22px; border-radius: 50%; border: 3px solid rgba(255, 255, 255, 0.35); border-top-color: var(--accent); animation: spin 0.8s linear infinite; pointer-events: none; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 3s; } }
</style>
