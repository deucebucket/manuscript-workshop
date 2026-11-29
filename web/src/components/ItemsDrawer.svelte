<script lang="ts">
  import Icon from './ui/Icon.svelte';
  import type { Page, Palette } from '../lib/api';
  import {
    allItemTags, allPaletteTags, encodeCompareTarget, filterItems, linksForItem,
    normalizeRot, normalizeTransform, transformSummary,
    type CompareTarget, type ItemLinkRec, type ItemTransform, type LinkEndpointKind, type SavedItem, type SavedItemRec,
  } from '../lib/items';
  import ItemThumb from './ItemThumb.svelte';

  let {
    m,
    pages,
    currentPage = null,
    items,
    links,
    palette = null,
    onStartCrop,
    onUpdateItem,
    onDeleteItem,
    onCreateLink,
    onDeleteLink,
    onGoPage,
    onCompare,
    onClose,
  }: {
    m: string;
    pages: Page[];
    currentPage?: string | null;
    items: SavedItemRec[];
    links: ItemLinkRec[];
    palette?: Palette | null;
    onStartCrop: () => void;
    onUpdateItem: (key: string, data: SavedItem) => Promise<void>;
    onDeleteItem: (key: string) => Promise<void>;
    onCreateLink: (fromKind: LinkEndpointKind, fromKey: string, toKind: LinkEndpointKind, toKey: string, label: string) => Promise<void>;
    onDeleteLink: (linkKey: string) => Promise<void>;
    onGoPage: (page: string, box?: { x: number; y: number; w: number; h: number } | null) => void;
    onCompare: (a: CompareTarget, b: CompareTarget) => void;
    onClose: () => void;
  } = $props();

  let tagFilter = $state('');
  let query = $state('');
  let expandedKey = $state<string | null>(null);
  let tab = $state<'transform' | 'links' | 'tags'>('links');
  let customTag = $state('');
  let linkTargetKind = $state<LinkEndpointKind>('item');
  let linkTargetKey = $state('');
  let linkLabel = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);

  // Two-slot compare picker inside drawer (compare any two pages, two items, or page + item)
  let pinA = $state<CompareTarget | null>(null);
  let pinB = $state<CompareTarget | null>(null);

  const itemsByKey = $derived(new Map(items.map((x) => [x.key, x])));
  const tagCounts = $derived(allItemTags(items));
  const paletteTags = $derived(allPaletteTags(palette));
  const shown = $derived(filterItems(items, tagFilter, query));
  const pageLabel = (p: string) => pages.find((x) => x.page === p)?.label ?? p;

  function toggleExpand(key: string, which: 'transform' | 'links' | 'tags' = 'links') {
    if (expandedKey === key && tab === which) { expandedKey = null; return; }
    expandedKey = key;
    tab = which;
    error = null;
    linkLabel = '';
    const otherItem = items.find((x) => x.key !== key);
    if (otherItem) { linkTargetKind = 'item'; linkTargetKey = otherItem.key; }
    else { linkTargetKind = 'page'; linkTargetKey = pages.find((p) => p.page !== itemsByKey.get(key)?.data.page)?.page ?? pages[0]?.page ?? ''; }
  }

  async function patchTransform(it: SavedItemRec, patch: Partial<ItemTransform>) {
    busy = true; error = null;
    try {
      const next = normalizeTransform({ ...it.data.transform, ...patch });
      await onUpdateItem(it.key, { ...it.data, transform: next });
    } catch (e) { error = String(e instanceof Error ? e.message : e); }
    finally { busy = false; }
  }

  async function toggleTag(it: SavedItemRec, tag: string) {
    const clean = tag.trim();
    if (!clean) return;
    busy = true; error = null;
    try {
      const exists = it.data.tags.some((t) => t.toLowerCase() === clean.toLowerCase());
      const nextTags = exists ? it.data.tags.filter((t) => t.toLowerCase() !== clean.toLowerCase()) : [...it.data.tags, clean];
      await onUpdateItem(it.key, { ...it.data, tags: nextTags });
    } catch (e) { error = String(e instanceof Error ? e.message : e); }
    finally { busy = false; }
  }

  async function addCustomTag(it: SavedItemRec) {
    if (!customTag.trim()) return;
    await toggleTag(it, customTag);
    customTag = '';
  }

  async function addLink(it: SavedItemRec) {
    if (!linkTargetKey) return;
    busy = true; error = null;
    try {
      await onCreateLink('item', it.key, linkTargetKind, linkTargetKey, linkLabel.trim() || 'related');
      linkLabel = '';
    } catch (e) { error = String(e instanceof Error ? e.message : e); }
    finally { busy = false; }
  }

  function pinTarget(t: CompareTarget) {
    const enc = encodeCompareTarget(t);
    if (pinA && encodeCompareTarget(pinA) === enc) { pinA = null; return; }
    if (pinB && encodeCompareTarget(pinB) === enc) { pinB = null; return; }
    if (!pinA) pinA = t;
    else pinB = t;
  }

  function targetName(t: CompareTarget): string {
    if (t.kind === 'page') return `Page ${pageLabel(t.page)}`;
    const it = itemsByKey.get(t.key);
    return it ? `${it.data.title} (${it.data.page})` : t.key;
  }
</script>

<section class="drawer" aria-label="Saved items drawer" data-test="items-drawer">
  <header class="dhead">
    <div class="dtitle">
      <h2>Saved items</h2>
      <span class="cnt">{items.length}</span>
    </div>
    <div class="dacts">
      {#if currentPage}
        <button type="button" class="crop-btn" data-test="drawer-crop-btn" onclick={onStartCrop}><Icon name="crop" size={16} /> Crop</button>
      {/if}
      <button type="button" class="sm-btn" data-test="drawer-compare-btn" title="Open side-by-side reading view"
              onclick={() => {
                const a: CompareTarget = pinA ?? (items[0] ? { kind: 'item', key: items[0].key } : { kind: 'page', page: currentPage ?? pages[0]?.page ?? 'f1r' });
                const b: CompareTarget = pinB ?? (items[1] ? { kind: 'item', key: items[1].key } : { kind: 'page', page: pages.find((p) => p.page !== (a.kind === 'page' ? a.page : itemsByKey.get(a.key)?.data.page))?.page ?? pages[0]?.page ?? 'f1r' });
                onCompare(a, b);
              }}>◫ Split</button>
      <button type="button" class="x" aria-label="Close items drawer" onclick={onClose}>&times;</button>
    </div>
  </header>

  {#if pinA || pinB}
    <div class="pinbar" data-test="drawer-pinbar">
      <div class="pins">
        <span><b>A:</b> {pinA ? targetName(pinA) : 'pick…'}</span>
        <span><b>B:</b> {pinB ? targetName(pinB) : 'pick…'}</span>
      </div>
      <div class="pinacts">
        <button type="button" class="primary sm" disabled={!pinA || !pinB} onclick={() => pinA && pinB && onCompare(pinA, pinB)}>◫ Compare A &amp; B</button>
        <button type="button" class="sm-btn" onclick={() => { pinA = null; pinB = null; }}>Clear</button>
      </div>
    </div>
  {/if}

  <div class="controls">
    <div class="searchrow">
      <input type="search" bind:value={query} placeholder="Filter items by title, page, tag…" aria-label="Search saved items" data-test="drawer-search" />
      {#if query}<button type="button" class="clr" aria-label="Clear search" onclick={() => (query = '')}><Icon name="x" size={14} /></button>{/if}
    </div>
    {#if tagCounts.length > 0}
      <div class="tagstrip" role="toolbar" aria-label="Filter items by tag" data-test="drawer-tag-filter">
        <button type="button" class="tchip" class:on={tagFilter === ''} onclick={() => (tagFilter = '')}>All ({items.length})</button>
        {#each tagCounts as tc (tc.tag)}
          <button type="button" class="tchip" class:on={tagFilter.toLowerCase() === tc.tag.toLowerCase()}
                  onclick={() => (tagFilter = tagFilter.toLowerCase() === tc.tag.toLowerCase() ? '' : tc.tag)}>
            #{tc.tag} <small>{tc.count}</small>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if error}<p class="err" role="alert">{error}</p>{/if}

  <div class="list" data-test="drawer-list">
    {#if shown.length === 0}
      <div class="empty">
        {#if items.length === 0}
          <p>No saved items yet.</p>
          <p class="muted">Use <b>Crop an item to the shelf</b> on any page to save a region, tag it, and link it to other pages.</p>
          {#if currentPage}<button type="button" class="primary" onclick={onStartCrop}>Crop on {pageLabel(currentPage)}</button>{/if}
        {:else}
          <p class="muted">No items match {tagFilter ? `#${tagFilter}` : ''} {query ? `“${query}”` : ''}.</p>
          <button type="button" class="sm-btn" onclick={() => { tagFilter = ''; query = ''; }}>Show all items</button>
        {/if}
      </div>
    {:else}
      {#each shown as it (it.key)}
        {@const itemLinks = linksForItem(links, it.key, itemsByKey)}
        {@const tfDesc = transformSummary(it.data.transform)}
        {@const isOpen = expandedKey === it.key}
        <article class="card" class:open={isOpen} data-test={`drawer-item-${it.key}`}>
          <div class="card-top">
            <button type="button" class="thumb-btn" title={`Go to ${it.data.page}`} onclick={() => onGoPage(it.data.page, it.data.box)}>
              <ItemThumb {m} item={it} size={64} />
            </button>
            <div class="meta">
              <div class="title-row">
                <strong class="it-title">{it.data.title}</strong>
                <button type="button" class="pg-badge" title={`Open ${it.data.page}`} onclick={() => onGoPage(it.data.page, it.data.box)}>{pageLabel(it.data.page)}</button>
              </div>
              {#if it.data.tags.length}
                <div class="tags-row">
                  {#each it.data.tags as t}<span class="tag-pill">#{t}</span>{/each}
                </div>
              {/if}
              <div class="subline">
                <span><Icon name="columns" size={12} /> {itemLinks.length}</span>
                {#if tfDesc}<span class="tf-badge">{tfDesc}</span>{/if}
              </div>
            </div>
          </div>

          <div class="card-btns">
            <button type="button" class:on={isOpen && tab === 'links'} data-test={`item-links-btn-${it.key}`} onclick={() => toggleExpand(it.key, 'links')}>Links ({itemLinks.length})</button>
            <button type="button" class:on={isOpen && tab === 'transform'} data-test={`item-tf-btn-${it.key}`} onclick={() => toggleExpand(it.key, 'transform')}>↻ Rotate / Inv</button>
            <button type="button" class:on={isOpen && tab === 'tags'} data-test={`item-tags-btn-${it.key}`} onclick={() => toggleExpand(it.key, 'tags')}>Tags</button>
            <button type="button" title="Pin item for side-by-side compare"
                    class:on={(pinA?.kind === 'item' && pinA.key === it.key) || (pinB?.kind === 'item' && pinB.key === it.key)}
                    onclick={() => pinTarget({ kind: 'item', key: it.key })}>◫ Pin</button>
          </div>

          {#if isOpen}
            <div class="card-body">
              {#if tab === 'transform'}
                <div class="tf-bar" data-test={`item-tf-panel-${it.key}`}>
                  <button type="button" disabled={busy} onclick={() => patchTransform(it, { rotation: normalizeRot((it.data.transform?.rotation ?? 0) - 90) })}>↺ −90°</button>
                  <button type="button" disabled={busy} data-test={`item-rot90-${it.key}`} onclick={() => patchTransform(it, { rotation: normalizeRot((it.data.transform?.rotation ?? 0) + 90) })}>↻ +90°</button>
                  <button type="button" disabled={busy} class:on={normalizeRot(it.data.transform?.rotation ?? 0) === 180} onclick={() => patchTransform(it, { rotation: normalizeRot(it.data.transform?.rotation ?? 0) === 180 ? 0 : 180 })}>180°</button>
                  <button type="button" disabled={busy} class:on={!!it.data.transform?.invert} data-test={`item-invert-${it.key}`} onclick={() => patchTransform(it, { invert: !it.data.transform?.invert })}>◑ Invert</button>
                  <button type="button" disabled={busy} class:on={!!it.data.transform?.mirror} onclick={() => patchTransform(it, { mirror: !it.data.transform?.mirror })}>⇋ Mirror</button>
                  <button type="button" disabled={busy} class:on={!!it.data.transform?.flip_v} onclick={() => patchTransform(it, { flip_v: !it.data.transform?.flip_v })}>⇅ Flip V</button>
                  <button type="button" disabled={busy} onclick={() => patchTransform(it, { rotation: 0, invert: false, mirror: false, flip_v: false, contrast: 1, filter: 'normal' })}>Reset</button>
                </div>
                <label class="angle-row">Angle {normalizeRot(it.data.transform?.rotation ?? 0)}°
                  <input type="range" min="0" max="359" step="1" value={normalizeRot(it.data.transform?.rotation ?? 0)}
                         onchange={(e) => patchTransform(it, { rotation: Number(e.currentTarget.value) })} />
                </label>
                <div class="tf-extra">
                  <button type="button" class="sm-btn" onclick={() => onCompare({ kind: 'page', page: it.data.page }, { kind: 'item', key: it.key })}>◫ View beside {pageLabel(it.data.page)}</button>
                  <button type="button" class="danger sm-btn" disabled={busy} onclick={() => confirm(`Delete saved item “${it.data.title}”?`) && onDeleteItem(it.key)}>Delete</button>
                </div>
              {:else if tab === 'tags'}
                <div class="tag-edit" data-test={`item-tags-panel-${it.key}`}>
                  <div class="custom-tag-row">
                    <input type="text" bind:value={customTag} placeholder="Add tag (e.g. pod)…" onkeydown={(e) => e.key === 'Enter' && addCustomTag(it)} />
                    <button type="button" class="sm-btn" disabled={busy || !customTag.trim()} onclick={() => addCustomTag(it)}>+ Add</button>
                  </div>
                  {#if paletteTags.length > 0}
                    <small class="muted">From tag palette (click to toggle):</small>
                    <div class="pal-chips">
                      {#each paletteTags as pt (pt)}
                        {@const active = it.data.tags.some((t) => t.toLowerCase() === pt.toLowerCase())}
                        <button type="button" class="tchip" class:on={active} disabled={busy} onclick={() => toggleTag(it, pt)}>#{pt}</button>
                      {/each}
                    </div>
                  {/if}
                  {#if it.data.tags.length > 0}
                    <small class="muted">Active tags (click to remove):</small>
                    <div class="pal-chips">
                      {#each it.data.tags as t (t)}
                        <button type="button" class="tchip on" disabled={busy} onclick={() => toggleTag(it, t)}>#{t} ✕</button>
                      {/each}
                    </div>
                  {/if}
                </div>
              {:else}
                <div class="links-panel" data-test={`item-links-panel-${it.key}`}>
                  {#if itemLinks.length > 0}
                    <ul class="lks">
                      {#each itemLinks as lk (lk.key)}
                        <li>
                          <div class="lk-head">
                            <span class="lk-dir" title={lk.direction === 'out' ? 'Outgoing link' : 'Incoming link'}>{lk.direction === 'out' ? '→' : '←'}</span>
                            <span class="lk-lbl">{lk.label || 'connected'}</span>
                            <button type="button" class="lk-del" title="Remove connection" aria-label="Remove connection" onclick={() => onDeleteLink(lk.key)}><Icon name="x" size={14} /></button>
                          </div>
                          <div class="lk-target">
                            {#if lk.otherKind === 'item' && lk.otherItem}
                              <ItemThumb {m} item={lk.otherItem} size={38} />
                              <div class="lk-info">
                                <b>{lk.otherItem.data.title}</b>
                                <small>{pageLabel(lk.otherItem.data.page)}</small>
                              </div>
                            {:else}
                              <div class="lk-info">
                                <b>Page {pageLabel(lk.otherKey)}</b>
                                <small>folio link</small>
                              </div>
                            {/if}
                          </div>
                          <div class="lk-acts">
                            {#if lk.otherKind === 'item' && lk.otherItem}
                              <button type="button" class="primary xs" data-test={`lk-compare-items-${lk.key}`}
                                      onclick={() => onCompare({ kind: 'item', key: it.key }, { kind: 'item', key: lk.otherKey })}>◫ Items</button>
                              <button type="button" class="xs" data-test={`lk-compare-pages-${lk.key}`}
                                      onclick={() => onCompare({ kind: 'page', page: it.data.page }, { kind: 'page', page: lk.otherItem!.data.page })}>◫ Pages ({it.data.page} | {lk.otherItem.data.page})</button>
                              <button type="button" class="xs" onclick={() => onGoPage(lk.otherItem!.data.page, lk.otherItem!.data.box)}>↗ {pageLabel(lk.otherItem.data.page)}</button>
                            {:else}
                              <button type="button" class="primary xs"
                                      onclick={() => onCompare({ kind: 'item', key: it.key }, { kind: 'page', page: lk.otherKey })}>◫ Item | Page</button>
                              <button type="button" class="xs"
                                      onclick={() => onCompare({ kind: 'page', page: it.data.page }, { kind: 'page', page: lk.otherKey })}>◫ Pages</button>
                              <button type="button" class="xs" onclick={() => onGoPage(lk.otherKey, null)}>↗ {pageLabel(lk.otherKey)}</button>
                            {/if}
                          </div>
                        </li>
                      {/each}
                    </ul>
                  {:else}
                    <p class="muted">No connections yet.</p>
                  {/if}

                  <div class="new-link">
                    <div class="nl-row">
                      <select aria-label="Target type" bind:value={linkTargetKind} onchange={() => {
                        if (linkTargetKind === 'item') linkTargetKey = items.find((x) => x.key !== it.key)?.key ?? '';
                        else linkTargetKey = pages.find((p) => p.page !== it.data.page)?.page ?? pages[0]?.page ?? '';
                      }}>
                        <option value="item">Item</option>
                        <option value="page">Page</option>
                      </select>
                      <select aria-label="Target" bind:value={linkTargetKey} data-test={`link-target-select-${it.key}`}>
                        {#if linkTargetKind === 'item'}
                          {#each items.filter((x) => x.key !== it.key) as other (other.key)}
                            <option value={other.key}>{other.data.title} ({pageLabel(other.data.page)})</option>
                          {/each}
                        {:else}
                          {#each pages as pg (pg.page)}
                            <option value={pg.page}>{pg.label}</option>
                          {/each}
                        {/if}
                      </select>
                    </div>
                    <div class="nl-row">
                      <input type="text" bind:value={linkLabel} placeholder="Connection label (e.g. pod vs held object)" data-test={`link-label-input-${it.key}`}
                             onkeydown={(e) => e.key === 'Enter' && addLink(it)} />
                      <button type="button" class="primary xs" disabled={busy || !linkTargetKey} data-test={`link-save-btn-${it.key}`} onclick={() => addLink(it)}>Link</button>
                    </div>
                  </div>
                </div>
              {/if}
            </div>
          {/if}
        </article>
      {/each}
    {/if}
  </div>
</section>

<style>
  .drawer { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--panel); color: var(--text); overflow: hidden; }
  .dhead { display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 8px 8px 8px 12px; border-bottom: 1px solid var(--line); flex: none; }
  .dtitle { display: flex; align-items: center; gap: 6px; min-width: 0; }
  h2 { margin: 0; font-size: 0.98rem; white-space: nowrap; }
  .cnt { font-size: 0.74rem; font-weight: 700; padding: 1px 7px; border-radius: 999px; background: var(--panel-2); color: var(--accent); border: 1px solid var(--line); }
  .dacts { display: flex; align-items: center; gap: 4px; flex: none; }
  .crop-btn { min-height: 34px; padding: 0 9px; border-radius: 8px; border: 1px solid var(--agent, #46d6c8); background: rgba(70, 214, 200, 0.14); color: #9ff3ea; font: 700 0.8rem system-ui, sans-serif; cursor: pointer; }
  .crop-btn:hover { background: var(--agent, #46d6c8); color: #111; }
  .sm-btn { min-height: 34px; padding: 0 9px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.8rem system-ui, sans-serif; cursor: pointer; }
  .sm-btn:hover { border-color: var(--accent); }
  .x { width: 36px; height: 36px; border: 0; background: none; color: var(--text); font-size: 1.4rem; cursor: pointer; }

  .pinbar { padding: 6px 10px; background: rgba(232, 176, 75, 0.12); border-bottom: 1px solid var(--accent); display: grid; gap: 6px; flex: none; }
  .pins { display: grid; gap: 2px; font-size: 0.78rem; }
  .pinacts { display: flex; gap: 6px; }

  .controls { padding: 8px 10px; border-bottom: 1px solid var(--line); display: grid; gap: 6px; flex: none; }
  .searchrow { display: flex; align-items: center; gap: 4px; background: var(--bg); border: 1px solid var(--line); border-radius: 9px; padding: 0 8px; }
  .searchrow input { flex: 1; min-width: 0; min-height: 34px; border: 0; background: transparent; color: var(--text); font: inherit; font-size: 0.88rem; outline: none; }
  .clr { border: 0; background: none; color: var(--muted); cursor: pointer; }
  .tagstrip { display: flex; flex-wrap: wrap; gap: 4px; max-height: 76px; overflow-y: auto; }
  .tchip { min-height: 28px; padding: 0 8px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.76rem system-ui, sans-serif; cursor: pointer; }
  .tchip.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .tchip small { opacity: 0.75; }

  .err { margin: 6px 10px 0; padding: 6px 8px; border-radius: 8px; background: #4a1d17; color: #ffd6cf; font-size: 0.8rem; flex: none; }

  .list { flex: 1; min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 8px 10px 14px; display: grid; gap: 8px; align-content: start; }
  .empty { text-align: center; padding: 20px 10px; display: grid; gap: 8px; justify-items: center; }
  .muted { margin: 0; color: var(--muted); font-size: 0.8rem; }

  .card { background: var(--panel-2); border: 1px solid var(--line); border-radius: 11px; padding: 8px; display: grid; gap: 7px; min-width: 0; }
  .card.open { border-color: var(--accent); }
  .card-top { display: flex; gap: 8px; min-width: 0; }
  .thumb-btn { border: 0; padding: 0; background: none; cursor: pointer; flex: none; border-radius: 8px; }
  .meta { flex: 1; min-width: 0; display: grid; gap: 3px; align-content: start; }
  .title-row { display: flex; align-items: start; justify-content: space-between; gap: 6px; min-width: 0; }
  .it-title { font-size: 0.88rem; overflow-wrap: anywhere; line-height: 1.25; }
  .pg-badge { flex: none; padding: 1px 6px; border-radius: 6px; border: 1px solid var(--line); background: var(--bg); color: var(--accent); font: 700 0.72rem ui-monospace, monospace; cursor: pointer; }
  .tags-row { display: flex; flex-wrap: wrap; gap: 3px; }
  .tag-pill { font-size: 0.7rem; padding: 0 6px; border-radius: 999px; background: rgba(70, 214, 200, 0.16); color: #9ff3ea; border: 1px solid rgba(70, 214, 200, 0.35); }
  .subline { display: flex; align-items: center; gap: 8px; font-size: 0.74rem; color: var(--muted); flex-wrap: wrap; }
  .tf-badge { color: var(--accent); font-weight: 600; }

  .card-btns { display: flex; flex-wrap: wrap; gap: 4px; }
  .card-btns button { flex: 1 1 auto; min-height: 30px; padding: 0 7px; border-radius: 7px; border: 1px solid var(--line); background: var(--bg); color: var(--text); font: 600 0.74rem system-ui, sans-serif; cursor: pointer; white-space: nowrap; }
  .card-btns button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }

  .card-body { border-top: 1px solid var(--line); padding-top: 7px; display: grid; gap: 7px; min-width: 0; }
  .tf-bar { display: flex; flex-wrap: wrap; gap: 4px; }
  .tf-bar button { min-height: 32px; padding: 0 8px; border-radius: 7px; border: 1px solid var(--line); background: var(--bg); color: var(--text); font: 600 0.76rem system-ui, sans-serif; cursor: pointer; }
  .tf-bar button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .angle-row { display: grid; gap: 2px; font-size: 0.76rem; color: var(--muted); }
  .angle-row input { width: 100%; accent-color: var(--accent); }
  .tf-extra { display: flex; gap: 6px; justify-content: space-between; flex-wrap: wrap; }
  .danger { color: #ffb4a8 !important; border-color: #7d3228 !important; }

  .tag-edit { display: grid; gap: 6px; }
  .custom-tag-row { display: flex; gap: 4px; }
  .custom-tag-row input { flex: 1; min-width: 0; min-height: 32px; padding: 4px 8px; border-radius: 7px; border: 1px solid var(--line); background: var(--bg); color: var(--text); font: inherit; font-size: 0.82rem; }
  .pal-chips { display: flex; flex-wrap: wrap; gap: 4px; }

  .links-panel { display: grid; gap: 7px; }
  .lks { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .lks li { background: var(--bg); border: 1px solid var(--line); border-radius: 8px; padding: 6px; display: grid; gap: 5px; }
  .lk-head { display: flex; align-items: center; gap: 5px; font-size: 0.78rem; }
  .lk-dir { color: var(--agent, #46d6c8); font-weight: 700; }
  .lk-lbl { flex: 1; min-width: 0; font-weight: 700; color: var(--accent); overflow-wrap: anywhere; }
  .lk-del { border: 0; background: none; color: var(--muted); cursor: pointer; font-size: 0.85rem; }
  .lk-target { display: flex; align-items: center; gap: 7px; min-width: 0; }
  .lk-info { display: grid; min-width: 0; font-size: 0.8rem; }
  .lk-info b { overflow-wrap: anywhere; }
  .lk-info small { color: var(--muted); font-size: 0.72rem; }
  .lk-acts { display: flex; flex-wrap: wrap; gap: 4px; }

  .new-link { display: grid; gap: 5px; padding-top: 5px; border-top: 1px dashed var(--line); }
  .nl-row { display: flex; gap: 4px; min-width: 0; }
  .nl-row select, .nl-row input { min-height: 32px; padding: 3px 6px; border-radius: 7px; border: 1px solid var(--line); background: var(--bg); color: var(--text); font: inherit; font-size: 0.8rem; min-width: 0; }
  .nl-row select:first-child { flex: 0 0 72px; }
  .nl-row select:last-child, .nl-row input { flex: 1; }

  .primary { min-height: 36px; padding: 0 12px; border-radius: 8px; border: 0; background: var(--accent); color: var(--on-accent); font: 700 0.82rem system-ui, sans-serif; cursor: pointer; }
  .primary.sm { min-height: 32px; font-size: 0.78rem; }
  .xs { min-height: 28px; padding: 0 8px; border-radius: 6px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.74rem system-ui, sans-serif; cursor: pointer; }
  .primary.xs { background: var(--accent); color: var(--on-accent); border: 0; font-weight: 700; }
  button:disabled { opacity: 0.4; cursor: default; }
</style>
