<script lang="ts">
  import { onMount } from 'svelte';
  import type { AppCtx } from '../../lib/appcommands';
  import { toMenuItem, useCommands } from '../../lib/cmdhost';
  import { feat } from '../../lib/featurestore.svelte';
  import { fitCount } from '../../lib/overflow';
  import { LIVE_FILTERS, vt } from '../../lib/viewtools.svelte';
  import { AUTO_HIDE_MS, barItems, clampBar, defaultBarPos, loadPrefs, otherLayers, presetEntries, savePrefs, type BarPlace, type Pt } from '../../lib/viewerbar';
  import Icon from '../ui/Icon.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  // The viewer's own toolbar, built from the shared spec (design/viewer-toolbar.json): the same items,
  // order, labels and tooltips as the native app. By default it floats over the page; it can be
  // dragged by its grip, docked above or below the page, and fades out when the pointer rests.
  let { ctx }: { ctx: AppCtx } = $props();
  const host = useCommands<AppCtx>();
  const init = loadPrefs();
  let place = $state<BarPlace>(init.place);
  let pos = $state<Pt | null>(init.pos);
  let autoHide = $state(init.autoHide);
  $effect(() => savePrefs({ place, pos, autoHide }));

  const items = $derived(barItems(ctx, (id) => host.registry.get(id)));

  let root: HTMLDivElement | undefined = $state();
  let itemsEl: HTMLDivElement | undefined = $state();
  let area = $state({ w: 0, h: 0 });
  let barW = $state(0), barH = $state(0);
  let itemsW = $state(0);
  let coarse = $state(typeof matchMedia !== 'undefined' && matchMedia('(pointer: coarse)').matches);
  let narrow = $state(typeof matchMedia !== 'undefined' && matchMedia('(max-width: 899px)').matches);
  const floating = $derived(place === 'float');
  // While the Text and image panel is open (top right of the page, 340 px wide) a floating bar keeps
  // out of its way: it is laid out and clamped in the page width less the panel's.
  const PANEL_ROOM = 340 + 16;
  const reserve = $derived(floating && ctx.textToolsOpen && !narrow && area.w > PANEL_ROOM + 200 ? PANEL_ROOM : 0);
  const room = $derived({ w: Math.max(0, area.w - reserve), h: area.h });

  // How many items fit; with room to spare each also shows its short label.
  // Room for the items: the page width less the grip when floating (the bar then shrinks to its items).
  const avail = $derived(floating ? Math.max(0, room.w - 16 - 52) : itemsW);
  const btn = $derived(coarse || narrow ? 44 : 36);
  const GAP = 4;
  const iconW = $derived(items.map(() => btn));
  const textW = $derived(items.map((it) => 20 + 8 + Math.ceil(it.label.length * 8.5) + 24));
  // Floating on a wide screen, the bar always shows its labels and wraps onto a second row when it
  // must (as the native app's bar does); docked, labels show only when the row has room for them.
  const withText = $derived(!narrow && avail > 0 && (floating || textW.reduce((a, w) => a + w, 0) + GAP * items.length <= avail));
  const count = $derived(avail ? fitCount(iconW, avail, btn + GAP, GAP, 0) : items.length);
  const shown = $derived(withText ? items : items.slice(0, count));
  const folded = $derived(withText ? [] : items.slice(count));

  const cmdOf = (id: string) => host.registry.get(id);
  const foldedMenu = (it: (typeof items)[number]): MenuItem => {
    if (it.kind === 'filter') return { kind: 'item', id: 'filter', label: `Filter: ${filterName}`, run: () => {}, disabled: true };
    const c = cmdOf(it.id)!;
    return { ...toMenuItem(host, c, ctx), label: `${it.label}: ${c.label}` } as MenuItem;
  };
  const extraIds = ['view.zoom_in', 'view.zoom_out', 'view.fit', 'view.rotate_free', 'view.filters', 'page.first', 'page.last'];
  const extra = $derived<MenuItem[]>(extraIds.map((id) => host.registry.get(id)).filter((c) => !!c && (c.when?.(ctx) ?? true)).map((c) => toMenuItem(host, c!, ctx)));
  const more = $derived<MenuItem[]>([
    ...folded.filter((it) => it.kind !== 'filter').map(foldedMenu),
    ...(folded.some((it) => it.kind !== 'filter') && extra.length ? [{ kind: 'sep' } as MenuItem] : []),
    ...extra,
  ]);
  // A filter that folded away stays reachable: its picker moves into the overflow as its own menu section.
  const filterFolded = $derived(folded.some((it) => it.kind === 'filter'));

  const presets = $derived(presetEntries(vt.serverLayers));
  const rendered = $derived(otherLayers(vt.serverLayers));
  const filtersOn = $derived(feat.f.views.filters);
  const pendingId = $derived(vt.layerNote && !vt.layerNote.error && vt.browseFilter.startsWith('server:') ? vt.browseFilter.slice(7) : null);
  const srv = (id: string, label: string, note = '', disabled = false): MenuItem => ({ kind: 'item', id: `server:${id}`, label: note ? `${label} (${note})` : label, radio: true, checked: vt.browseFilter === `server:${id}`, disabled, run: () => (vt.browseFilter = `server:${id}`) });
  const filterItems = $derived<MenuItem[]>([
    { kind: 'heading', label: 'Presets' } as MenuItem,
    ...presets.map((p) => {
      const base = p.recommended ? `${p.label} (recommended)` : p.label;
      if (!filtersOn) return srv(p.id, base, 'filters are off on this server', true);
      return srv(p.id, base, p.id === pendingId ? 'rendering...' : p.rendered ? '' : 'renders when picked');
    }),
    { kind: 'heading', label: 'Live filter' },
    ...LIVE_FILTERS.map((f): MenuItem => ({ kind: 'item', id: f.id, label: f.label, radio: true, checked: vt.browseFilter === f.id, run: () => (vt.browseFilter = f.id) })),
    ...(rendered.length ? [{ kind: 'heading', label: 'Rendered layers' } as MenuItem, ...rendered.map((l) => srv(l.id, l.label))] : []),
  ]);
  const filterName = $derived(vt.browseFilter.startsWith('server:')
    ? (vt.serverLayers.find((l) => `server:${l.id}` === vt.browseFilter)?.label ?? presets.find((p) => `server:${p.id}` === vt.browseFilter)?.label ?? 'Rendered layer') + (vt.layerNote?.error ? ' (not available)' : vt.layerNote ? ' (rendering...)' : '')
    : LIVE_FILTERS.find((f) => f.id === vt.browseFilter)?.label ?? 'Original');

  const gripMenu = $derived<MenuItem[]>([
    { kind: 'item', id: 'p-float', label: 'Float over the page', radio: true, checked: place === 'float', run: () => (place = 'float') },
    { kind: 'item', id: 'p-above', label: 'Dock above the page', radio: true, checked: place === 'above', run: () => (place = 'above') },
    { kind: 'item', id: 'p-below', label: 'Dock below the page', radio: true, checked: place === 'below', run: () => (place = 'below') },
    { kind: 'sep' },
    { kind: 'item', id: 'p-hide', label: 'Hide automatically', checked: autoHide, disabled: !floating, run: () => (autoHide = !autoHide) },
  ]);

  // Position: kept inside the page area, also after a resize.
  const spot = $derived(clampBar(pos ?? defaultBarPos({ w: barW, h: barH }, room), { w: barW, h: barH }, room));

  let dragging = $state(false);
  let moved = false;
  let grab: { id: number; dx: number; dy: number; x0: number; y0: number } | null = null;
  function gripDown(e: PointerEvent) {
    if (!floating || (e.pointerType === 'mouse' && e.button !== 0)) return;
    grab = { id: e.pointerId, dx: e.clientX - spot.x, dy: e.clientY - spot.y, x0: e.clientX, y0: e.clientY };
    moved = false;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function gripMove(e: PointerEvent) {
    if (!grab || e.pointerId !== grab.id) return;
    if (!moved && Math.hypot(e.clientX - grab.x0, e.clientY - grab.y0) < 4) return;
    moved = dragging = true;
    pos = clampBar({ x: e.clientX - grab.dx, y: e.clientY - grab.dy }, { w: barW, h: barH }, room);
  }
  function gripUp(e: PointerEvent) { if (grab && e.pointerId === grab.id) { grab = null; dragging = false; } }
  // A drag must not also open the grip menu.
  function gripClick(e: MouseEvent) { if (moved) { e.stopPropagation(); e.preventDefault(); moved = false; } }
  function gripKey(e: KeyboardEvent) {
    const d = { ArrowLeft: [-16, 0], ArrowRight: [16, 0], ArrowUp: [0, -16], ArrowDown: [0, 16] }[e.key as 'ArrowLeft'];
    if (!floating || !d || !e.altKey) return;
    e.preventDefault(); e.stopPropagation();
    pos = clampBar({ x: spot.x + d[0], y: spot.y + d[1] }, { w: barW, h: barH }, room);
  }

  // Auto-hide: floating only, after AUTO_HIDE_MS without pointer movement over the viewer.
  let faded = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let over = false;
  const busy = () => over || !!root?.contains(document.activeElement) || !!root?.querySelector('[aria-expanded="true"]');
  function arm() {
    clearTimeout(timer);
    faded = false;
    if (!floating || !autoHide) return;
    timer = setTimeout(() => { if (busy()) arm(); else faded = true; }, AUTO_HIDE_MS);
  }
  $effect(() => { void floating; void autoHide; arm(); });

  onMount(() => {
    const parent = root!.parentElement!;
    // The page area: the viewer's own slot when the text pane sits beside it, so the bar never covers the text.
    const slot = () => parent.querySelector<HTMLElement>('.viewer-slot');
    const measureArea = () => { const v = slot(); area = { w: v?.clientWidth || parent.clientWidth, h: parent.clientHeight }; };
    const ro = new ResizeObserver(() => { measureArea(); if (root) { barW = root.offsetWidth; barH = root.offsetHeight; } });
    ro.observe(parent); ro.observe(root!);
    const v0 = slot(); if (v0) ro.observe(v0);
    measureArea();
    const wake = () => arm();
    parent.addEventListener('pointermove', wake);
    parent.addEventListener('pointerdown', wake);
    window.addEventListener('keydown', wake);
    const mq = matchMedia('(max-width: 899px)'), mc = matchMedia('(pointer: coarse)');
    const onq = () => { narrow = mq.matches; coarse = mc.matches; };
    mq.addEventListener('change', onq); mc.addEventListener('change', onq);
    return () => { clearTimeout(timer); ro.disconnect(); parent.removeEventListener('pointermove', wake); parent.removeEventListener('pointerdown', wake); window.removeEventListener('keydown', wake); mq.removeEventListener('change', onq); mc.removeEventListener('change', onq); };
  });
  $effect(() => { if (itemsEl) { const ro = new ResizeObserver(() => (itemsW = itemsEl!.clientWidth)); ro.observe(itemsEl); itemsW = itemsEl.clientWidth; return () => ro.disconnect(); } });
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="vbar" class:float={floating} class:above={place === 'above'} class:below={place === 'below'} class:faded={floating && faded} class:dragging
     bind:this={root} data-place={place} role="toolbar" aria-label="Image tools"
     style:left={floating ? `${spot.x}px` : null} style:top={floating ? `${spot.y}px` : null}
     style:max-width={floating && room.w ? `${Math.max(120, room.w - 16)}px` : null}
     onpointerenter={() => { over = true; }} onpointerleave={() => { over = false; arm(); }}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grip" class:movable={floating} onpointerdown={gripDown} onpointermove={gripMove} onpointerup={gripUp} onpointercancel={gripUp} onclickcapture={gripClick} onkeydowncapture={gripKey}>
    <Menu items={gripMenu} label={floating ? 'Toolbar position and behaviour. Drag to move; Alt and arrow keys also move it.' : 'Toolbar position and behaviour'} icon="dots-six-vertical" align="start" />
  </div>
  <div class="items" bind:this={itemsEl}>
    {#each shown as it (it.id)}
      {#if it.kind === 'filter'}
        <Menu items={filterItems} label={`${it.tooltip} Now: ${filterName}.`} icon="sliders-horizontal" text={withText ? it.label : null} align="start" pressed={vt.browseFilter !== 'normal'} />
      {:else}
        {@const c = cmdOf(it.id)!}
        {@const on = c.checked?.(ctx)}
        <button type="button" class={withText ? 'ws-btn ghost' : 'ws-icon ghost'} data-cmd={it.id} title={it.tooltip} aria-label={it.tooltip}
                aria-pressed={on === undefined ? undefined : on} disabled={!host.registry.isEnabled(c, ctx)} onclick={() => host.run(it.id)}>
          <Icon name={c.icon} />{#if withText}<span>{it.label}</span>{/if}
        </button>
      {/if}
    {/each}
    {#if filterFolded}
      <Menu items={filterItems} label={`Image filter: ${filterName}`} icon="sliders-horizontal" align="start" pressed={vt.browseFilter !== 'normal'} />
    {/if}
    {#if more.length}<Menu items={more} label={folded.length ? 'More tools' : 'More'} icon="dots-three" />{/if}
  </div>
  {#if vt.layerNote}
    <span class="fnote" class:err={vt.layerNote.error} role="status">{vt.layerNote.text}</span>
  {/if}
  {#if vt.angleOpen}
    <label class="angle">
      <span>Angle</span>
      <input type="range" min="-180" max="180" step="1" bind:value={vt.rotation} aria-label="Rotation angle in degrees" />
      <output>{vt.rotation}°</output>
    </label>
  {/if}
</div>

<style>
  .vbar {
    display: flex; align-items: center; gap: var(--ws-space-1); min-width: 0; box-sizing: border-box;
    min-height: var(--ws-size-toolbar); padding: 0 var(--ws-space-2);
    background: var(--ws-color-surface); border-bottom: 1px solid var(--ws-color-border);
  }
  .vbar.above { order: 0; }
  .vbar.below { order: 3; border-bottom: 0; border-top: 1px solid var(--ws-color-border); }
  .vbar.float {
    position: absolute; z-index: 9; width: max-content; max-width: calc(100% - 16px); padding: 2px var(--ws-space-1);
    border: 1px solid var(--ws-color-border); border-radius: var(--ws-radius-xl); box-shadow: var(--ws-elevation-2);
    background: color-mix(in srgb, var(--ws-color-surface) 92%, transparent); backdrop-filter: blur(6px);
    transition: opacity var(--ws-motion-fast, 0.15s) ease, visibility 0s;
  }
  .vbar.float.faded { opacity: 0; visibility: hidden; pointer-events: none; transition: opacity 0.4s ease, visibility 0s 0.4s; }
  .vbar.dragging { box-shadow: var(--ws-elevation-3); }
  .grip { flex: none; display: flex; }
  .grip.movable { cursor: grab; touch-action: none; }
  .dragging .grip { cursor: grabbing; }
  .items { display: flex; align-items: center; gap: var(--ws-space-1); min-width: 0; flex: 1; overflow: hidden; padding: 4px; margin: -4px; }
  .vbar.float .items { flex-wrap: wrap; overflow: visible; }
  .fnote { flex: none; font-size: var(--ws-type-caption-size); color: var(--ws-color-text-muted); white-space: nowrap; }
  .fnote.err { color: var(--ws-color-danger, var(--ws-color-text)); font-weight: 600; }
  .angle { display: flex; align-items: center; gap: var(--ws-space-2); flex: none; font-size: var(--ws-type-caption-size); color: var(--ws-color-text-muted); }
  .angle input { width: 120px; accent-color: var(--ws-color-accent); }
  .angle output { min-width: 4ch; text-align: right; color: var(--ws-color-text); font-variant-numeric: tabular-nums; }
  @media (max-width: 899px) {
    .vbar { min-height: calc(var(--ws-size-touch) + var(--ws-space-1)); }
    .vbar.below { padding-bottom: env(safe-area-inset-bottom); }
    .vbar.float { flex-wrap: nowrap; max-height: calc(var(--ws-size-touch) + var(--ws-space-2)); overflow: hidden; }
    .angle span { display: none; }
    .angle input { width: 88px; }
    .vbar :global(.ws-icon), .vbar :global(.ws-btn) { min-width: 40px; min-height: 40px; }
  }
  @media (prefers-reduced-motion: reduce) {
    .vbar.float, .vbar.float.faded { transition: none; }
  }
</style>
