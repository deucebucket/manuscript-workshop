<script lang="ts">
  // Renders persistent OpenSeadragon crop overlays for saved reading items on this page.
  import OpenSeadragon from 'openseadragon';
  import type { ItemLinkRec, SavedItemRec } from '../lib/items';

  let { viewer, imageW, imageH, items, links = [], selectedItemKey = null, onSelectItem }: {
    viewer: any;
    imageW: number;
    imageH: number;
    items: SavedItemRec[];
    links?: ItemLinkRec[];
    selectedItemKey?: string | null;
    onSelectItem: (key: string) => void;
  } = $props();

  function linkCount(key: string): number {
    let n = 0;
    for (const l of links) {
      if ((l.data.from_kind === 'item' && l.data.from_key === key) || (l.data.to_kind === 'item' && l.data.to_key === key)) n++;
    }
    return n;
  }

  $effect(() => {
    const v = viewer;
    if (!v || !v.world?.getItemAt(0)) return;
    const made: { el: HTMLElement; tracker: any }[] = [];
    const toVp = (nx: number, ny: number) => v.world.getItemAt(0).imageToViewportCoordinates(nx * imageW, ny * imageH);

    for (const it of items) {
      const b = it.data.box;
      const nLinks = linkCount(it.key);
      const el = document.createElement('button');
      el.type = 'button';
      el.className = 'item-marker' + (it.key === selectedItemKey ? ' selected' : '');
      el.dataset.itemKey = it.key;
      el.dataset.test = `item-marker-${it.key}`;
      const tagStr = it.data.tags.length ? ` [${it.data.tags.join(', ')}]` : '';
      el.setAttribute('aria-label', `Saved item: ${it.data.title}${tagStr}${nLinks ? ` (${nLinks} connection${nLinks === 1 ? '' : 's'})` : ''}`);
      el.title = `${it.data.title}${tagStr}${nLinks ? ` · ${nLinks} link${nLinks === 1 ? '' : 's'}` : ''} — click for connections`;

      const pill = document.createElement('span');
      pill.className = 'im-pill';
      pill.setAttribute('aria-hidden', 'true');
      const short = it.data.tags[0] ? `#${it.data.tags[0]}` : it.data.title.slice(0, 14);
      pill.textContent = nLinks > 0 ? `${short} · ${nLinks} link${nLinks === 1 ? '' : 's'}` : short;
      el.appendChild(pill);

      const tracker = new OpenSeadragon.MouseTracker({
        element: el,
        clickHandler: (e: any) => { if (e.quick) onSelectItem(it.key); },
      });
      el.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); onSelectItem(it.key); }
      });

      const p0 = toVp(b.x, b.y);
      const p1 = toVp(b.x + b.w, b.y + b.h);
      v.addOverlay({
        element: el,
        location: new OpenSeadragon.Rect(p0.x, p0.y, Math.max(0.005, p1.x - p0.x), Math.max(0.005, p1.y - p0.y)),
      });
      made.push({ el, tracker });
    }

    return () => {
      for (const m of made) {
        m.tracker.destroy();
        try { v.removeOverlay(m.el); } catch { /* viewer gone */ }
      }
    };
  });
</script>

<style>
  :global(.item-marker) {
    position: relative;
    min-width: 28px; min-height: 28px; padding: 0; margin: 0;
    border: 2.5px solid #46d6c8;
    border-radius: 6px;
    background: rgba(70, 214, 200, 0.14);
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.85), inset 0 0 0 1px rgba(255, 255, 255, 0.25);
    cursor: pointer; touch-action: none;
  }
  :global(.item-marker:hover) {
    background: rgba(70, 214, 200, 0.26);
    border-color: var(--accent);
  }
  :global(.item-marker.selected) {
    border-color: var(--accent);
    border-width: 3px;
    background: rgba(232, 176, 75, 0.24);
    box-shadow: 0 0 0 2px #000, 0 0 12px rgba(232, 176, 75, 0.65);
  }
  :global(.item-marker:focus-visible) {
    outline: 3px solid var(--focus);
    outline-offset: 1px;
  }
  :global(.item-marker .im-pill) {
    position: absolute;
    left: -2px;
    top: -22px;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(16, 20, 22, 0.92);
    color: #9ff3ea;
    border: 1px solid #46d6c8;
    font: 700 11px/1.35 system-ui, sans-serif;
    white-space: nowrap;
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.65);
  }
  :global(.item-marker.selected .im-pill) {
    background: var(--accent);
    color: var(--on-accent);
    border-color: #17120b;
  }
</style>
