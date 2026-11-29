<script lang="ts">
  import OpenSeadragon from 'openseadragon';
  import { api, type Page, type PageDetail, tilesBase } from '../lib/api';
  import {
    encodeCompareTarget, linksForItem, normalizeRot, normalizeTransform, transformSummary,
    type CompareTarget, type ItemLinkRec, type ItemTransform, type SavedItem, type SavedItemRec,
  } from '../lib/items';
  import ItemMarkers from './ItemMarkers.svelte';
  import ItemThumb from './ItemThumb.svelte';

  let {
    m,
    pages,
    items,
    links,
    targetA,
    targetB,
    onChangeTargets,
    onUpdateItem,
    onOpenPage,
  }: {
    m: string;
    pages: Page[];
    items: SavedItemRec[];
    links: ItemLinkRec[];
    targetA: CompareTarget;
    targetB: CompareTarget;
    onChangeTargets: (a: CompareTarget, b: CompareTarget) => void;
    onUpdateItem: (key: string, data: SavedItem) => Promise<void>;
    onOpenPage: (page: string, box?: { x: number; y: number; w: number; h: number } | null) => void;
  } = $props();

  const itemsByKey = $derived(new Map(items.map((x) => [x.key, x])));
  const pageLabel = (p: string) => pages.find((x) => x.page === p)?.label ?? p;

  interface PaneState {
    detail: PageDetail | null;
    viewer: any;
    host: HTMLDivElement | undefined;
    rot: number;
    invert: boolean;
    mirror: boolean;
    itemZoom: number;
    saving: boolean;
    savedNote: string | null;
  }

  let paneA = $state<PaneState>({ detail: null, viewer: null, host: undefined, rot: 0, invert: false, mirror: false, itemZoom: 1, saving: false, savedNote: null });
  let paneB = $state<PaneState>({ detail: null, viewer: null, host: undefined, rot: 0, invert: false, mirror: false, itemZoom: 1, saving: false, savedNote: null });

  function pageForTarget(t: CompareTarget): string | null {
    return t.kind === 'page' ? t.page : null;
  }

  // Load PageDetail for each pane when it targets a page.
  $effect(() => {
    const p = pageForTarget(targetA);
    if (!p) { paneA.detail = null; return; }
    let live = true;
    api.page(m, p).then((d) => { if (live) paneA.detail = d; }, () => { if (live) paneA.detail = null; });
    return () => { live = false; };
  });

  $effect(() => {
    const p = pageForTarget(targetB);
    if (!p) { paneB.detail = null; return; }
    let live = true;
    api.page(m, p).then((d) => { if (live) paneB.detail = d; }, () => { if (live) paneB.detail = null; });
    return () => { live = false; };
  });

  function mountOsd(pane: PaneState, detail: PageDetail) {
    if (!pane.host) return () => {};
    const v = OpenSeadragon({
      element: pane.host,
      tileSources: `${tilesBase(detail)}/info.json`,
      showNavigationControl: false,
      showNavigator: false,
      gestureSettingsTouch: { clickToZoom: false, pinchToZoom: true, dblClickToZoom: true, flickEnabled: true },
      gestureSettingsMouse: { clickToZoom: false },
      animationTime: 0.4,
      visibilityRatio: 0.5,
      minZoomImageRatio: 0.7,
      maxZoomPixelRatio: 3,
    });
    v.addHandler('open', () => {
      pane.viewer = v;
      v.viewport.setRotation(pane.rot);
      v.viewport.setFlip(pane.mirror);
    });
    return () => { pane.viewer = null; v.destroy(); };
  }

  $effect(() => {
    const d = paneA.detail;
    const h = paneA.host;
    if (!d || !h) return;
    return mountOsd(paneA, d);
  });

  $effect(() => {
    const d = paneB.detail;
    const h = paneB.host;
    if (!d || !h) return;
    return mountOsd(paneB, d);
  });

  $effect(() => { paneA.viewer?.viewport?.setRotation?.(paneA.rot); });
  $effect(() => { paneA.viewer?.viewport?.setFlip?.(paneA.mirror); });
  $effect(() => { paneB.viewer?.viewport?.setRotation?.(paneB.rot); });
  $effect(() => { paneB.viewer?.viewport?.setFlip?.(paneB.mirror); });

  async function saveItemTransform(pane: PaneState, it: SavedItemRec, patch: Partial<ItemTransform>) {
    pane.saving = true;
    pane.savedNote = null;
    try {
      const next = normalizeTransform({ ...it.data.transform, ...patch });
      await onUpdateItem(it.key, { ...it.data, transform: next });
      pane.savedNote = 'Saved';
      setTimeout(() => { if (pane.savedNote === 'Saved') pane.savedNote = null; }, 2000);
    } finally {
      pane.saving = false;
    }
  }

  function setSide(which: 'A' | 'B', next: CompareTarget) {
    if (which === 'A') onChangeTargets(next, targetB);
    else onChangeTargets(targetA, next);
  }
</script>

{#snippet paneView(which: 'A' | 'B', target: CompareTarget, pane: PaneState)}
  {@const item = target.kind === 'item' ? itemsByKey.get(target.key) ?? null : null}
  {@const pageItems = target.kind === 'page' ? items.filter((x) => x.data.page === target.page) : []}
  {@const itemLinks = item ? linksForItem(links, item.key, itemsByKey) : []}
  <section class="pane" data-test={`compare-pane-${which.toLowerCase()}`}>
    <header class="pbar">
      <div class="seg" role="radiogroup" aria-label={`Pane ${which} mode`}>
        <button type="button" role="radio" aria-checked={target.kind === 'page'} class:on={target.kind === 'page'}
                onclick={() => setSide(which, { kind: 'page', page: item?.data.page ?? pages[0]?.page ?? 'f1r' })}>Page</button>
        <button type="button" role="radio" aria-checked={target.kind === 'item'} class:on={target.kind === 'item'}
                disabled={items.length === 0}
                onclick={() => {
                  const first = (target.kind === 'page' ? items.find((x) => x.data.page === target.page) : null) ?? items[0];
                  if (first) setSide(which, { kind: 'item', key: first.key });
                }}>Item</button>
      </div>

      {#if target.kind === 'page'}
        <select class="pick" aria-label={`Pane ${which} page`} value={target.page}
                onchange={(e) => setSide(which, { kind: 'page', page: e.currentTarget.value })}>
          {#each pages as pg (pg.page)}<option value={pg.page}>{pg.label}</option>{/each}
        </select>
        <button type="button" class="sm" title={`Open ${pageLabel(target.page)} in reading viewer`}
                onclick={() => onOpenPage(target.page, null)}>↗ Read</button>
      {:else}
        <select class="pick" aria-label={`Pane ${which} item`} value={target.key}
                onchange={(e) => setSide(which, { kind: 'item', key: e.currentTarget.value })}>
          {#each items as it (it.key)}<option value={it.key}>{it.data.title} ({pageLabel(it.data.page)})</option>{/each}
        </select>
        {#if item}
          <button type="button" class="sm" title={`Open ${pageLabel(item.data.page)} in reading viewer`}
                  onclick={() => onOpenPage(item.data.page, item.data.box)}>↗ {pageLabel(item.data.page)}</button>
        {/if}
      {/if}
    </header>

    <div class="pstage">
      {#if target.kind === 'page'}
        {#if pane.detail}
          {#key `${pane.detail.manuscript}/${pane.detail.page}`}
            <div class="osd-box" bind:this={pane.host} style:filter={pane.invert ? 'invert(1)' : null}></div>
          {/key}
          {#if pane.viewer}
            <ItemMarkers viewer={pane.viewer} imageW={pane.detail.image.width} imageH={pane.detail.image.height}
                         items={pageItems} {links}
                         onSelectItem={(k) => setSide(which, { kind: 'item', key: k })} />
          {/if}
        {:else}
          <p class="loading">Loading {pageLabel(target.page)}…</p>
        {/if}

        <div class="pcontrols">
          <button type="button" onclick={() => (pane.rot = normalizeRot(pane.rot - 90))}>↺ −90°</button>
          <button type="button" onclick={() => (pane.rot = normalizeRot(pane.rot + 90))}>↻ +90°</button>
          <button type="button" class:on={pane.mirror} onclick={() => (pane.mirror = !pane.mirror)}>⇋ Mirror</button>
          <button type="button" class:on={pane.invert} onclick={() => (pane.invert = !pane.invert)}>◑ Invert</button>
          {#if pageItems.length > 0}
            <span class="sep"></span>
            {#each pageItems as pi (pi.key)}
              <button type="button" class="item-jump" onclick={() => setSide(which, { kind: 'item', key: pi.key })}>{pi.data.title}</button>
            {/each}
          {/if}
        </div>
      {:else if item}
        <div class="item-stage" data-test={`compare-item-stage-${which.toLowerCase()}`}>
          <div class="item-zoom-box" style:transform={`scale(${pane.itemZoom})`}>
            <ItemThumb {m} {item} highRes={true} />
          </div>
          {#if pane.savedNote}<span class="saved-pill" data-test={`compare-saved-${which.toLowerCase()}`}>{pane.savedNote}</span>{/if}
        </div>

        <div class="pcontrols item-ctl" data-test={`compare-item-controls-${which.toLowerCase()}`}>
          <button type="button" disabled={pane.saving} data-test={`compare-rot-left-${which.toLowerCase()}`}
                  onclick={() => saveItemTransform(pane, item, { rotation: normalizeRot((item.data.transform?.rotation ?? 0) - 90) })}>↺ −90°</button>
          <button type="button" disabled={pane.saving} data-test={`compare-rot-right-${which.toLowerCase()}`}
                  onclick={() => saveItemTransform(pane, item, { rotation: normalizeRot((item.data.transform?.rotation ?? 0) + 90) })}>↻ +90°</button>
          <button type="button" disabled={pane.saving} class:on={normalizeRot(item.data.transform?.rotation ?? 0) === 180}
                  onclick={() => saveItemTransform(pane, item, { rotation: normalizeRot(item.data.transform?.rotation ?? 0) === 180 ? 0 : 180 })}>180°</button>
          <span class="rot-readout" data-test={`compare-rot-val-${which.toLowerCase()}`}>{normalizeRot(item.data.transform?.rotation ?? 0)}°</span>
          <button type="button" disabled={pane.saving} class:on={!!item.data.transform?.invert} data-test={`compare-invert-${which.toLowerCase()}`}
                  onclick={() => saveItemTransform(pane, item, { invert: !item.data.transform?.invert })}>◑ Invert</button>
          <button type="button" disabled={pane.saving} class:on={!!item.data.transform?.mirror}
                  onclick={() => saveItemTransform(pane, item, { mirror: !item.data.transform?.mirror })}>⇋ Mirror</button>
          <button type="button" disabled={pane.saving} class:on={!!item.data.transform?.flip_v}
                  onclick={() => saveItemTransform(pane, item, { flip_v: !item.data.transform?.flip_v })}>⇅ Flip V</button>
          <button type="button" disabled={pane.saving}
                  onclick={() => saveItemTransform(pane, item, { rotation: 0, invert: false, mirror: false, flip_v: false, contrast: 1, filter: 'normal' })}>Reset</button>
          <span class="sep"></span>
          <button type="button" aria-label="Zoom out crop" onclick={() => (pane.itemZoom = Math.max(0.5, Number((pane.itemZoom / 1.2).toFixed(2))))}>−</button>
          <button type="button" aria-label="Reset crop zoom" onclick={() => (pane.itemZoom = 1)}>{Math.round(pane.itemZoom * 100)}%</button>
          <button type="button" aria-label="Zoom in crop" onclick={() => (pane.itemZoom = Math.min(4, Number((pane.itemZoom * 1.2).toFixed(2))))}>+</button>
        </div>

        <footer class="item-foot">
          <div class="if-meta">
            <b>{item.data.title}</b>
            <span class="muted">{pageLabel(item.data.page)}</span>
            {#if transformSummary(item.data.transform)}<span class="tf">{transformSummary(item.data.transform)}</span>{/if}
            {#each item.data.tags as t}<span class="tag">#{t}</span>{/each}
          </div>
          {#if itemLinks.length > 0}
            <div class="if-links">
              {#each itemLinks as lk (lk.key)}
                <button type="button" class="lk-chip"
                        onclick={() => setSide(which === 'A' ? 'B' : 'A', lk.otherKind === 'item' ? { kind: 'item', key: lk.otherKey } : { kind: 'page', page: lk.otherKey })}>
                  {lk.label || 'linked'}: {lk.otherKind === 'item' ? (lk.otherItem?.data.title ?? lk.otherKey) : pageLabel(lk.otherKey)}
                </button>
              {/each}
            </div>
          {/if}
        </footer>
      {:else}
        <p class="loading">Item not found.</p>
      {/if}
    </div>
  </section>
{/snippet}

<div class="compare" data-test="compare-view">
  <div class="cbar">
    <strong>◫ Side-by-Side Reading</strong>
    <button type="button" class="sm" onclick={() => onChangeTargets(targetB, targetA)}>⇄ Swap</button>
    <span class="hint-txt">Compare two pages, two cropped items, or a page beside an item. Item rotations &amp; inversions save automatically.</span>
  </div>
  <div class="panes">
    {@render paneView('A', targetA, paneA)}
    {@render paneView('B', targetB, paneB)}
  </div>
</div>

<style>
  .compare { height: 100%; min-height: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); background: var(--bg); color: var(--text); overflow: hidden; }
  .cbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; padding: 6px 10px; background: var(--panel); border-bottom: 1px solid var(--line); font-size: 0.86rem; }
  .hint-txt { color: var(--muted); font-size: 0.78rem; }
  .panes { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 2px; background: var(--line); min-height: 0; overflow: hidden; }
  @media (max-width: 799px) {
    .panes { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr) minmax(0, 1fr); }
  }
  .pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--bg); overflow: hidden; }
  .pbar { display: flex; align-items: center; gap: 6px; padding: 6px 8px; background: var(--panel); border-bottom: 1px solid var(--line); flex: none; min-width: 0; }
  .seg { display: flex; border: 1px solid var(--line); border-radius: 8px; overflow: hidden; flex: none; }
  .seg button { min-height: 32px; padding: 0 9px; border: 0; background: var(--panel-2); color: var(--text); font: 600 0.78rem system-ui, sans-serif; cursor: pointer; }
  .seg button.on { background: var(--accent); color: var(--on-accent); font-weight: 700; }
  .pick { flex: 1; min-width: 0; min-height: 32px; padding: 2px 8px; border-radius: 8px; border: 1px solid var(--line); background: var(--bg); color: var(--text); font: inherit; font-size: 0.84rem; text-overflow: ellipsis; }
  .sm { min-height: 32px; padding: 0 9px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.78rem system-ui, sans-serif; cursor: pointer; white-space: nowrap; flex: none; }
  .sm:hover { border-color: var(--accent); }

  .pstage { flex: 1; min-height: 0; display: flex; flex-direction: column; position: relative; overflow: hidden; }
  .osd-box { flex: 1; min-height: 0; width: 100%; background: #0c0a08; }
  .item-stage { flex: 1; min-height: 0; position: relative; display: grid; place-items: center; overflow: hidden; background: #0c0a08; padding: 12px; }
  .item-zoom-box { width: 100%; height: 100%; display: grid; place-items: center; transition: transform 0.12s ease-out; }
  .saved-pill { position: absolute; top: 8px; right: 8px; padding: 3px 9px; border-radius: 999px; background: rgba(20, 26, 20, 0.9); color: #9be3b4; border: 1px solid #3c7d56; font: 700 0.74rem system-ui, sans-serif; }
  .loading { margin: auto; color: var(--muted); }

  .pcontrols { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; padding: 5px 8px; background: var(--panel); border-top: 1px solid var(--line); flex: none; }
  .pcontrols button { min-height: 30px; padding: 0 8px; border-radius: 7px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.76rem system-ui, sans-serif; cursor: pointer; white-space: nowrap; }
  .pcontrols button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .rot-readout { font: 700 0.76rem ui-monospace, monospace; color: var(--accent); padding: 0 4px; }
  .sep { width: 1px; height: 20px; background: var(--line); margin: 0 2px; }
  .item-jump { border-color: var(--agent, #46d6c8) !important; color: #9ff3ea !important; }

  .item-foot { padding: 6px 8px; background: var(--panel-2); border-top: 1px solid var(--line); display: grid; gap: 5px; flex: none; }
  .if-meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; font-size: 0.8rem; }
  .muted { color: var(--muted); }
  .tf { color: var(--accent); font-weight: 600; font-size: 0.75rem; }
  .tag { padding: 0 6px; border-radius: 999px; background: rgba(70, 214, 200, 0.16); color: #9ff3ea; font-size: 0.72rem; }
  .if-links { display: flex; flex-wrap: wrap; gap: 4px; }
  .lk-chip { min-height: 26px; padding: 0 8px; border-radius: 999px; border: 1px solid var(--accent); background: rgba(232, 176, 75, 0.12); color: var(--text); font: 600 0.74rem system-ui, sans-serif; cursor: pointer; }
  .lk-chip:hover { background: var(--accent); color: var(--on-accent); }
  button:disabled { opacity: 0.4; cursor: default; }
</style>
