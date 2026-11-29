<script lang="ts">
  // Renders no DOM of its own: it keeps one OpenSeadragon overlay per
  // annotation that has a region, and removes them when it goes away.
  import OpenSeadragon from 'openseadragon';
  import type { Annotation, Shape } from '../lib/api';
  import { authorKind } from '../lib/authors';

  let { viewer, imageW, imageH, annotations, selectedId, onSelect }: {
    viewer: any; imageW: number; imageH: number; annotations: Annotation[];
    selectedId: number | null; onSelect: (id: number) => void;
  } = $props();

  const GLYPH: Record<string, string> = { note: '', question: '?', finding: '★', footnote: 'f', tag: '#' };

  function bounds(s: Shape): { x: number; y: number; w: number; h: number } {
    if (s.type === 'point') return { x: s.x, y: s.y, w: 0, h: 0 };
    if (s.type === 'rect') return { x: s.x, y: s.y, w: s.w, h: s.h };
    const xs = s.pts.map((p) => p[0]), ys = s.pts.map((p) => p[1]);
    const x = Math.min(...xs), y = Math.min(...ys);
    return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
  }

  $effect(() => {
    const v = viewer;
    const made: { el: HTMLElement; tracker: any }[] = [];
    // Image px -> viewport coords; the image is one OSD tiled image at index 0.
    const toVp = (nx: number, ny: number) => v.world.getItemAt(0).imageToViewportCoordinates(nx * imageW, ny * imageH);

    for (const a of annotations) {
      if (!a.region) continue;
      const b = bounds(a.region.shape);
      const el = document.createElement('button');
      el.type = 'button';
      const isArea = a.region.shape.type !== 'point';
      el.className = `marker ${authorKind(a.author)} k-${a.kind}${isArea ? ' area' : ''}`;
      el.dataset.id = String(a.id);
      if (a.id === selectedId) el.classList.add('selected');
      el.setAttribute('aria-label', `${a.kind} by ${a.author}: ${a.body.slice(0, 60)}`);
      el.title = `${a.author}: ${a.body.slice(0, 200)}`; // hover preview
      const dot = document.createElement('span');
      dot.className = 'dot';
      dot.setAttribute('aria-hidden', 'true');
      dot.textContent = GLYPH[a.kind] ?? '';
      el.appendChild(dot);

      const tracker = new OpenSeadragon.MouseTracker({
        element: el,
        clickHandler: (e: any) => { if (e.quick) onSelect(a.id); },
      });
      el.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); onSelect(a.id); }
      });

      if (isArea) {
        const p0 = toVp(b.x, b.y), p1 = toVp(b.x + b.w, b.y + b.h);
        v.addOverlay({ element: el, location: new OpenSeadragon.Rect(p0.x, p0.y, p1.x - p0.x, p1.y - p0.y) });
      } else {
        v.addOverlay({ element: el, location: toVp(b.x, b.y), placement: OpenSeadragon.Placement.CENTER, checkResize: false });
      }
      made.push({ el, tracker });
    }

    return () => {
      for (const m of made) {
        m.tracker.destroy();
        try { v.removeOverlay(m.el); } catch { /* viewer already destroyed */ }
      }
    };
  });
</script>

<style>
  /* Overlay elements are created in JS, so these are global. */
  :global(.marker) {
    --c: var(--human);
    position: relative; display: grid; place-items: center;
    min-width: 44px; min-height: 44px; padding: 0; margin: 0;
    background: transparent; border: 0; cursor: pointer; touch-action: none;
  }
  :global(.marker.agent) { --c: var(--agent); }
  :global(.marker.model) { --c: var(--model); }
  :global(.marker .dot) {
    width: 24px; height: 24px; display: grid; place-items: center;
    background: var(--c); color: #111; font: 700 14px/1 system-ui, sans-serif;
    border: 2px solid #111; box-shadow: 0 0 0 2px #fff, 0 2px 6px rgba(0, 0, 0, 0.6);
    border-radius: 50%;
  }
  :global(.marker.agent .dot) { border-radius: 4px; transform: rotate(45deg); }
  :global(.marker.agent .dot) { font-size: 0; }
  :global(.marker.model .dot) { border-radius: 4px; }
  :global(.marker.selected .dot) { box-shadow: 0 0 0 2px #fff, 0 0 0 5px var(--c), 0 2px 8px rgba(0, 0, 0, 0.7); }
  :global(.marker:focus-visible) { outline: 3px solid var(--focus); outline-offset: 0; }
  /* Rect / polygon: outline the area; keep the 44 px minimum. */
  :global(.marker.area) { border: 2px solid var(--c); background: color-mix(in srgb, var(--c) 18%, transparent); box-shadow: 0 0 0 1px #000; }
  :global(.marker.area .dot) { display: none; }
  :global(.marker.area.selected) { border-width: 3px; background: color-mix(in srgb, var(--c) 30%, transparent); }
</style>
