<script lang="ts">
  /**
   * A sharp crop of one page, drawn from the page's tiles. Taps come back as page fractions.
   * Markers (the reader's) and refs (shown only after an answer) are drawn on top.
   */
  import { api } from '../api';
  import { pickScale, tilesFor, type Tile } from './tiles';
  import type { Crop } from './types';
  import type { Pt } from './reveal';
  import { growCrop, lineNumber, linePitch, ownedExtent, type Grown, type StrokeItem } from '../linecrop';

  let { m, crop: given, line = null, markers = [], refs = [], hits = [], interactive = false, onTap, onMarker, label = 'Page crop', maxHeight = '62dvh', zoomable = false }: {
    m: string; crop: Crop; /** A line ("p43:10" or "10") the crop shows: it then grows to the line's own ink, the rest is dimmed. */ line?: string | null; markers?: Pt[]; refs?: (Pt & { label?: string })[]; hits?: number[];
    interactive?: boolean; onTap?: (p: Pt) => void; onMarker?: (i: number) => void; label?: string; maxHeight?: string; zoomable?: boolean;
  } = $props();
  let zoom = $state(1);
  let grown = $state<Grown | null>(null);
  const crop = $derived<Crop>(grown ? { page: given.page, ...grown.crop } : given);

  let size = $state<{ W: number; H: number } | null>(null);
  let failed = $state(false);
  let el = $state<SVGSVGElement | null>(null);
  let boxW = $state(400);

  $effect(() => {
    const page = given.page;
    size = null; failed = false;
    api.page(m, page).then((d) => (size = { W: d.image.width, H: d.image.height }), () => (failed = true));
  });

  // Never cut the line's own ink: grow the crop to the strokes the tracer attributes to the line.
  $effect(() => {
    const ln = line, g = given;
    grown = null;
    if (!ln || !size) return;
    const { W, H } = size, n = lineNumber(ln);
    let live = true;
    (async () => {
      let items: StrokeItem[] = [], ow = W, oh = H;
      try {
        const metas = await api.pageOverlays(m, g.page);
        const meta = metas.find((x) => x.layer === 'inktrace') ?? metas.find((x) => x.layer.startsWith('inktrace'));
        if (meta) { const d = await api.overlayLayer(m, g.page, meta); items = d.items as StrokeItem[]; ow = d.width; oh = d.height; }
      } catch { /* no stroke data: the pitch fallback applies */ }
      let boxes: { x: number; y: number; w: number; h: number }[] = [];
      try { const ls = await api.pageText(m, g.page); boxes = (ls.find((l) => l.lines.some((x) => x.box)) ?? ls[0])?.lines.flatMap((x) => (x.box ? [x.box] : [])) ?? []; } catch { /* none */ }
      if (!live) return;
      const unit = g.w < 0.5;   // a unit of the line, not the whole line: only strokes over it count
      const ext = items.length ? ownedExtent(items, ow, oh, n, unit ? [g.x, g.x + g.w] : undefined) : null;
      grown = growCrop(g, ext, linePitch(boxes, g.h), W, H);
    })();
    return () => { live = false; };
  });
  const dimPath = $derived.by(() => {
    if (!grown || !size || !vb) return '';
    const o = { x: grown.own.x * size.W, y: grown.own.y * size.H, w: grown.own.w * size.W, h: grown.own.h * size.H };
    return `M${vb.x} ${vb.y}h${vb.w}v${vb.h}h${-vb.w}Z M${o.x} ${o.y}v${o.h}h${o.w}v${-o.h}Z`;
  });

  const base = $derived(`/iiif/${encodeURIComponent(m)}/${encodeURIComponent(crop.page)}`);
  const vb = $derived(size ? { x: crop.x * size.W, y: crop.y * size.H, w: crop.w * size.W, h: crop.h * size.H } : null);
  const dpr = typeof devicePixelRatio === 'number' ? Math.min(devicePixelRatio, 3) : 1;
  const tiles = $derived<Tile[]>(size && vb ? tilesFor(base, size.W, size.H, crop, pickScale(vb.w, boxW * zoom * dpr)) : []);
  // Marker radius in page pixels: about 14 screen pixels whatever the zoom.
  const r = $derived(vb ? (vb.w / Math.max(boxW * zoom, 1)) * 14 : 10);

  function tap(e: MouseEvent) {
    if (!interactive || !el || !size || e.button > 0) return;
    if ((e.target as Element).closest('.mk')) return;
    const ctm = el.getScreenCTM();
    if (!ctm) return;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(ctm.inverse());
    onTap?.({ x: p.x / size.W, y: p.y / size.H });
  }
</script>

<div class="wrap">
<div class="crop" class:zoomed={zoom > 1} bind:clientWidth={boxW} style:--maxh={maxHeight}>
  {#if failed}
    <p class="msg">This page could not be loaded.</p>
  {:else if vb && size}
    <svg bind:this={el} viewBox={`${vb.x} ${vb.y} ${vb.w} ${vb.h}`} role={interactive ? 'application' : 'img'} aria-label={label}
         class:interactive onclick={tap} style:aspect-ratio={`${vb.w} / ${vb.h}`} style:width={`${zoom * 100}%`}>
      {#each tiles as t (t.url)}<image href={t.url} x={t.x} y={t.y} width={t.w} height={t.h} preserveAspectRatio="none" />{/each}
      {#if dimPath}<path d={dimPath} fill-rule="evenodd" class="dim" data-test="line-dim" />{/if}
      {#each refs as p, i}
        <g class="ref" class:hit={hits.includes(i)}>
          <circle cx={p.x * size.W} cy={p.y * size.H} r={r * 1.15} />
        </g>
      {/each}
      {#each markers as p, i}
        <g class="mk" role="button" tabindex={interactive ? 0 : -1} aria-label={`Mark ${i + 1}${interactive ? ', tap to remove' : ''}`}
           onclick={() => interactive && onMarker?.(i)} onkeydown={(e) => { if (interactive && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); onMarker?.(i); } }}>
          <circle cx={p.x * size.W} cy={p.y * size.H} r={r} />
          <text x={p.x * size.W} y={p.y * size.H} dy="0.35em" font-size={r * 1.1}>{i + 1}</text>
        </g>
      {/each}
    </svg>
  {:else}
    <div class="ph" aria-hidden="true"></div>
  {/if}
</div>
{#if zoomable && vb}
  <div class="zoom" role="group" aria-label="Zoom">
    {#each [1, 2, 3] as z}<button type="button" aria-pressed={zoom === z} class:on={zoom === z} onclick={() => (zoom = z)}>{z}×</button>{/each}
  </div>
{/if}
</div>

<style>
  .wrap { position: relative; width: 100%; }
  .crop.zoomed { display: block; overflow: auto; max-height: var(--maxh); overscroll-behavior: contain; }
  .crop.zoomed svg { max-height: none; }
  .zoom { position: absolute; right: 8px; bottom: 8px; display: flex; gap: 0; border-radius: 12px; overflow: hidden; box-shadow: 0 2px 10px rgba(0,0,0,.5); }
  .zoom button { width: 44px; height: 44px; border: 0; background: rgba(20, 16, 12, 0.85); color: #f1e9da; font: inherit; font-weight: 700; cursor: pointer; }
  .zoom button.on { background: var(--accent); color: var(--on-accent); }
  .crop { width: 100%; display: flex; justify-content: center; background: var(--x-sunk, #000); border-radius: 14px; overflow: hidden; }
  svg { display: block; width: 100%; height: auto; max-height: var(--maxh); touch-action: manipulation; user-select: none; -webkit-user-select: none; }
  svg.interactive { cursor: crosshair; }
  .ph { width: 100%; aspect-ratio: 4 / 3; background: linear-gradient(90deg, transparent, rgba(255,255,255,.04), transparent); }
  .msg { padding: 24px; color: var(--muted); margin: 0; }
  .dim { fill: rgba(18, 14, 10, 0.62); pointer-events: none; }
  .mk { cursor: pointer; }
  .mk circle { fill: color-mix(in srgb, var(--human) 55%, transparent); stroke: #17120b; stroke-width: 2; vector-effect: non-scaling-stroke; }
  .mk text { fill: #17120b; text-anchor: middle; font-weight: 800; font-family: system-ui, sans-serif; pointer-events: none; }
  .mk:focus-visible circle { stroke: var(--focus); stroke-width: 4; }
  .ref circle { fill: none; stroke: var(--agent); stroke-width: 3; stroke-dasharray: 6 4; vector-effect: non-scaling-stroke; }
  .ref.hit circle { stroke-dasharray: none; }
</style>
