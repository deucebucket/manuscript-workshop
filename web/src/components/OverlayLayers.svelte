<script lang="ts">
  // Draws overlay layers (per-page vector strokes in the image's pixel frame). One OpenSeadragon overlay
  // per visible layer, each one SVG that covers the whole image, so it follows pan and zoom exactly like
  // the note markers do. Items are plain SVG paths built from one string (no component per item), and
  // taps are resolved by a hit test on the data, not on the DOM. The popup is the corrections path.
  import OpenSeadragon from 'openseadragon';
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { svgUrl, thumbSvg, type SymbolItem, type SymbolSet } from '../lib/lab';
  import type { Pt } from '../lib/coords';
  import {
    buildIndex, buildItemsSvg, hitTest, itemPath, safeColour, symbolRef,
    CORRECTION_KINDS, type Correction, type CorrectionKind, type OverlayData, type OverlayItem, type OverlayMeta, type OverlayPref,
  } from '../lib/overlay';

  export interface OverlayInfo { legend: string; classes: [string, string][]; loading: boolean; error: string | null; frameMismatch: boolean }

  let { viewer, imageW, imageH, m, p, metas, prefs, mirror = false, placing = false, onInfo = () => {}, onMarkWrong }: {
    viewer: any; imageW: number; imageH: number; m: string; p: string;
    metas: OverlayMeta[]; prefs: Record<string, OverlayPref>; mirror?: boolean; placing?: boolean;
    onInfo?: (layer: string, info: OverlayInfo) => void;
    onMarkWrong: (a: Correction) => Promise<void>;
  } = $props();

  interface Shown { el: HTMLElement; svg: SVGSVGElement; hl: SVGPathElement; data: OverlayData; bb: Float32Array }
  const shown = new Map<string, Shown>();
  const cache = new Map<string, { version: number; data: OverlayData; bb: Float32Array }>();
  let token = 0;

  let sel = $state<{ layer: string; label: string; item: OverlayItem | null; pt: Pt; px: Pt } | null>(null);
  let kind = $state<CorrectionKind | null>(null);
  let comment = $state('');
  let busy = $state(false);
  let done = $state<string | null>(null);
  let err = $state<string | null>(null);

  function remove(layer: string) {
    const s = shown.get(layer);
    if (!s) return;
    try { viewer.removeOverlay(s.el); } catch { /* viewer already destroyed */ }
    shown.delete(layer);
    if (sel?.layer === layer) sel = null;
  }

  function create(meta: OverlayMeta, c: { data: OverlayData; bb: Float32Array }) {
    const { data } = c;
    const el = document.createElement('div');
    el.className = 'ovl';
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', `0 0 ${data.width} ${data.height}`);
    svg.setAttribute('preserveAspectRatio', 'none');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.innerHTML = buildItemsSvg(data.items, data.styles);
    const hl = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    hl.setAttribute('class', 'hl');
    svg.appendChild(hl);
    el.appendChild(svg);
    const item = viewer.world.getItemAt(0);
    const p0 = item.imageToViewportCoordinates(0, 0), p1 = item.imageToViewportCoordinates(imageW, imageH);
    viewer.addOverlay({ element: el, location: new OpenSeadragon.Rect(p0.x, p0.y, p1.x - p0.x, p1.y - p0.y) });
    // Taps go through to the viewer; the data decides what was hit (see onClick).
    (el.parentElement as HTMLElement | null)?.style.setProperty('pointer-events', 'none');
    el.style.opacity = String(prefs[meta.layer]?.opacity ?? 0.8);
    svg.style.transform = mirror ? 'scaleX(-1)' : '';
    shown.set(meta.layer, { el, svg, hl, data, bb: c.bb });
  }

  /** Make the set of drawn layers match the switches. */
  function sync() {
    const my = ++token;
    const want = metas.filter((x) => prefs[x.layer]?.on);
    for (const layer of [...shown.keys()]) {
      if (!want.some((x) => x.layer === layer && shown.get(layer)!.data.version === x.version)) remove(layer);
    }
    for (const meta of want) {
      if (shown.has(meta.layer)) continue;
      const hit = cache.get(meta.layer);
      if (hit && hit.version === meta.version) { create(meta, hit); report(meta.layer, hit.data, false, null); continue; }
      onInfo(meta.layer, { legend: '', classes: [], loading: true, error: null, frameMismatch: false });
      api.overlayLayer(m, p, meta).then((data) => {
        const c = { version: meta.version, data, bb: buildIndex(data.items) };
        cache.set(meta.layer, c);
        report(meta.layer, data, false, null);
        if (my === token && viewer && prefs[meta.layer]?.on && !shown.has(meta.layer)) create(meta, c);
      }, (e) => onInfo(meta.layer, { legend: '', classes: [], loading: false, error: String(e?.message ?? e), frameMismatch: false }));
    }
  }
  function report(layer: string, d: OverlayData, loading: boolean, error: string | null) {
    const ratio = (d.width / d.height) / (imageW / imageH);
    onInfo(layer, {
      legend: d.legend, loading, error, frameMismatch: Math.abs(ratio - 1) > 0.01,
      classes: [...new Set(d.items.map((i) => i.class))].map((c) => [c, safeColour(d.styles[c])] as [string, string]),
    });
  }

  $effect(() => {
    // Track what the switches and the layer list say, then reconcile.
    void metas.map((x) => `${x.layer}:${x.version}:${prefs[x.layer]?.on}`).join(',');
    if (viewer) untrack(sync);
  });
  $effect(() => {
    // Opacity and mirror are style changes only: no rebuild.
    for (const [layer, s] of shown) {
      s.el.style.opacity = String(prefs[layer]?.opacity ?? 0.8);
      s.svg.style.transform = mirror ? 'scaleX(-1)' : '';
    }
    void metas.length;
  });
  // The highlight of the tapped item (drawn thick in white under a coloured core).
  $effect(() => {
    for (const [layer, s] of shown) {
      if (sel && sel.item && sel.layer === layer) {
        s.hl.setAttribute('d', itemPath(sel.item));
        s.hl.setAttribute('stroke', '#fff');
        s.hl.setAttribute('stroke-width', String(Math.max(6, (sel.item.pts[2] ?? 2) + 6)));
        s.hl.setAttribute('stroke-opacity', '0.9');
      } else s.hl.removeAttribute('d');
    }
  });

  function onClick(e: any) {
    if (!e.quick || placing || shown.size === 0) return;
    const ev = e.originalEvent as MouseEvent | undefined;
    const rect = (viewer.element as HTMLElement).getBoundingClientRect();
    const cx = (ev?.clientX ?? rect.left + e.position.x) - rect.left, cy = (ev?.clientY ?? rect.top + e.position.y) - rect.top;
    const item = viewer.world.getItemAt(0);
    const a = item.viewportToImageCoordinates(viewer.viewport.pointFromPixel(new OpenSeadragon.Point(cx, cy)));
    const b = item.viewportToImageCoordinates(viewer.viewport.pointFromPixel(new OpenSeadragon.Point(cx + 14, cy)));
    const tolImage = Math.hypot(b.x - a.x, b.y - a.y); // about a fingertip, in image pixels
    const here = { pt: { x: Math.min(1, Math.max(0, a.x / imageW)), y: Math.min(1, Math.max(0, a.y / imageH)) }, px: { x: a.x, y: a.y } };
    const layers = [...shown.entries()].reverse(); // last drawn wins
    for (const [layer, s] of layers) {
      const k = s.data.width / imageW;
      const i = hitTest(s.data.items, s.bb, a.x * k, a.y * k, tolImage * k);
      if (i >= 0) {
        e.preventDefaultAction = true;
        sel = { layer, label: s.data.label, item: s.data.items[i], ...here };
        kind = null; comment = ''; done = null; err = null;
        return;
      }
    }
    // Nothing hit. With a popup open the tap dismisses it; otherwise it marks this spot (a missing stroke or
    // loop has no stroke of its own, so where it is matters).
    if (sel) { sel = null; return; }
    const top = layers[0];
    e.preventDefaultAction = true;
    sel = { layer: top[0], label: top[1].data.label, item: null, ...here };
    kind = null; comment = ''; done = null; err = null;
  }
  $effect(() => {
    const v = viewer;
    if (!v) return;
    v.addHandler('canvas-click', onClick);
    return () => { try { v.removeHandler('canvas-click', onClick); } catch { /* gone */ } };
  });
  $effect(() => () => { for (const l of [...shown.keys()]) remove(l); });

  async function mark() {
    if (!sel || !kind || busy) return;
    busy = true; err = null;
    try {
      await onMarkWrong({
        // a stroke of a split layer is recorded against the part record that holds it, at that record's version
        ...(() => {
          const own = sel!.item ? shown.get(sel!.layer)?.data.partOf?.[sel!.item.id] : undefined;
          return own ? { layer: own[0], layerVersion: own[1] } : { layer: sel!.layer, layerVersion: metas.find((x) => x.layer === sel!.layer)?.version ?? null };
        })(),
        kind, stroke: sel.item?.id ?? null,
        px: sel.px, pt: sel.pt, comment,
      });
      done = `Marked ${sel.item ? `item ${sel.item.id}` : 'this spot'} wrong (${CORRECTION_KINDS.find((k) => k.id === kind)?.label.split(' (')[0].toLowerCase()}); a note was added.`; comment = '';
    } catch (e: any) { err = String(e?.message ?? e); } finally { busy = false; }
  }
  const HIDDEN_INFO = new Set(['symbol', 'fill']);
  const infoRows = $derived(sel?.item ? Object.entries(sel.item.info ?? {}).filter(([k]) => !HIDDEN_INFO.has(k)) : []);

  // A Symbol Lab image for the tapped item (info.symbol "<set>:<item>"). The Lab sets are listed once per
  // manuscript and kept; the SVG is shown as an <img> data URL like the Lab page does, so it cannot run script.
  let sets: Promise<SymbolSet[]> | null = null;
  let symUrl = $state<string | null>(null);
  $effect(() => {
    const ref = symbolRef(sel?.item?.info?.symbol);
    symUrl = null;
    if (!ref) return;
    let live = true;
    sets ??= api.symbols(m).catch((e) => { sets = null; throw e; });
    sets.then((all) => {
      const it: SymbolItem | undefined = all.find((x) => x.id === ref.set)?.items.find((i) => i.key === ref.key);
      if (live && it?.svg) symUrl = svgUrl(it.bbox ? thumbSvg(it) : it.svg);
    }).catch(() => { /* no image: show nothing extra */ });
    return () => { live = false; };
  });
</script>

{#if sel}
  <div class="opop" role="dialog" aria-label="Overlay item" tabindex="-1" onkeydown={(e) => { if (e.key === 'Escape') sel = null; }}>
    <div class="ohead"><b>{sel.label}</b> · {#if sel.item}item {sel.item.id} · class {sel.item.class}{:else}no stroke here{/if}
      <button type="button" class="ox" aria-label="Close" onclick={() => (sel = null)}>&times;</button></div>
    {#if symUrl}<img class="sym" src={symUrl} alt="" />{/if}
    {#if infoRows.length}<dl>{#each infoRows as [k, v]}<dt>{k}</dt><dd>{String(v)}</dd>{/each}</dl>{/if}
    {#if done}<p class="ok" role="status">{done}</p>{:else}
      <fieldset class="kinds"><legend>What is wrong? (required)</legend>
        {#each CORRECTION_KINDS as k (k.id)}
          {@const off = 'needsStroke' in k && k.needsStroke && !sel.item}
          <label class:on={kind === k.id} class:off><input type="radio" name="wrongkind" value={k.id} bind:group={kind} disabled={off} /> {k.label}</label>
        {/each}
      </fieldset>
      {#if !sel.item}<p class="tip">You tapped empty paper, so this marks a spot: something that should be drawn here.</p>{/if}
      <textarea bind:value={comment} rows="2" maxlength="500" placeholder="Optional comment" aria-label="Optional comment"></textarea>
      <div class="obtns"><button type="button" class="wrong" disabled={busy || !kind} onclick={mark}>Mark wrong</button></div>
    {/if}
    {#if err}<p class="bad" role="alert">{err}</p>{/if}
  </div>
{/if}

<style>
  :global(.ovl) { pointer-events: none; }
  :global(.ovl svg) { display: block; width: 100%; height: 100%; overflow: visible; pointer-events: none; transform-origin: center; }
  .opop {
    position: absolute; left: 12px; bottom: 68px; z-index: 4; width: min(340px, calc(100% - 76px));
    background: #fbf6e9; color: #1d150b; border-radius: 12px; padding: 8px 10px; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.6);
    border: 2px solid var(--accent); display: grid; gap: 6px; max-height: 70%; overflow-y: auto;
  }
  .ohead { font-size: 0.8rem; color: #5b4c34; display: flex; align-items: center; gap: 4px; }
  .ohead b { color: #1d150b; }
  .ox { margin-left: auto; width: 36px; height: 36px; border: 0; background: none; font-size: 1.4rem; cursor: pointer; color: #1d150b; }
  .sym { display: block; max-width: 280px; width: 100%; max-height: 220px; object-fit: contain; justify-self: center; background: #fff; border: 1px solid #c9b88f; border-radius: 8px; }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 1px 8px; margin: 0; font-size: 0.82rem; }
  dt { color: #5b4c34; }
  dd { margin: 0; overflow-wrap: anywhere; }
  textarea { font: inherit; font-size: 0.85rem; width: 100%; box-sizing: border-box; border: 1px solid #c9b88f; border-radius: 8px; padding: 6px; background: #fff; color: #1d150b; resize: vertical; }
  .kinds { border: 0; margin: 0; padding: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 4px; min-width: 0; }
  .kinds legend { grid-column: 1 / -1; float: left; width: 100%; }
  .kinds label:nth-of-type(3) { grid-column: 1 / -1; }
  .kinds legend { font-size: 0.8rem; color: #5b4c34; padding: 0; margin-bottom: 2px; }
  .kinds label { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 8px; border: 1px solid #c9b88f; border-radius: 10px; background: #fff; font-size: 0.85rem; line-height: 1.25; cursor: pointer; }
  .kinds label.on { background: #fde8e4; border-color: #a02a20; font-weight: 700; }
  .kinds label.off { opacity: 0.4; cursor: default; }
  .kinds input { width: 22px; height: 22px; flex: none; margin: 0; accent-color: #a02a20; }
  .tip { margin: 0; font-size: 0.8rem; color: #5b4c34; }
  .obtns { display: flex; gap: 6px; }
  .wrong { min-height: 48px; flex: 1; padding: 0 14px; border-radius: 8px; border: 1px solid #a02a20; background: #fff; color: #a02a20; font-weight: 700; cursor: pointer; }
  .wrong:disabled { opacity: 0.5; cursor: default; }
  .ok { margin: 0; font-size: 0.85rem; color: #1f6b2a; font-weight: 600; }
  .bad { margin: 0; font-size: 0.82rem; color: #a02a20; }
  button:focus-visible, textarea:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
