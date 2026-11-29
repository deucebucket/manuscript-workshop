<script lang="ts">
  import type { AppCtx } from '../../lib/appcommands';
  import { toMenuItem, useCommands } from '../../lib/cmdhost';
  import { LIVE_FILTERS, vt } from '../../lib/viewtools.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';
  import Toolbar from './Toolbar.svelte';

  // The viewer's own toolbar, docked above the page (below it on phones). It takes its own row, so
  // the page is fitted into the space left and nothing covers it.
  let { ctx }: { ctx: AppCtx } = $props();
  const host = useCommands<AppCtx>();
  const cmds = $derived(host.registry.visible(ctx, 'viewer'));
  const extra = $derived<MenuItem[]>(['view.upside_down', 'page.first', 'page.last'].map((id) => host.registry.get(id)).filter((c) => !!c && (c.when?.(ctx) ?? true)).map((c) => toMenuItem(host, c!, ctx)));

  const filterItems = $derived<MenuItem[]>([
    { kind: 'heading', label: 'Live filter' },
    ...LIVE_FILTERS.map((f): MenuItem => ({ kind: 'item', id: f.id, label: f.label, radio: true, checked: vt.browseFilter === f.id, run: () => (vt.browseFilter = f.id) })),
    ...(vt.serverLayers.length ? [{ kind: 'heading', label: 'Rendered layers' } as MenuItem] : []),
    ...vt.serverLayers.filter((l) => l.id !== 'original').map((l): MenuItem => ({ kind: 'item', id: `server:${l.id}`, label: l.label, radio: true, checked: vt.browseFilter === `server:${l.id}`, run: () => (vt.browseFilter = `server:${l.id}`) })),
  ]);
  const filterName = $derived(vt.browseFilter.startsWith('server:')
    ? vt.serverLayers.find((l) => `server:${l.id}` === vt.browseFilter)?.label ?? 'Rendered layer'
    : LIVE_FILTERS.find((f) => f.id === vt.browseFilter)?.label ?? 'Original');
</script>

<div class="vbar">
  <Toolbar commands={cmds} {ctx} label="Image tools" align="start" {extra} pinned={3}>
    {#snippet lead()}
      <Menu items={filterItems} label={`Image filter: ${filterName}`} icon="sliders-horizontal" align="start" pressed={vt.browseFilter !== 'normal'} />
    {/snippet}
  </Toolbar>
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
    display: flex; align-items: center; gap: var(--ws-space-2); min-width: 0; box-sizing: border-box;
    height: var(--ws-size-toolbar); padding: 0 var(--ws-space-2);
    background: var(--ws-color-surface); border-bottom: 1px solid var(--ws-color-border);
  }
  .angle { display: flex; align-items: center; gap: var(--ws-space-2); flex: none; font-size: var(--ws-type-caption-size); color: var(--ws-color-text-muted); }
  .angle input { width: 120px; accent-color: var(--ws-color-accent); }
  .angle output { min-width: 4ch; text-align: right; color: var(--ws-color-text); font-variant-numeric: tabular-nums; }
  @media (max-width: 899px) {
    .vbar { border-bottom: 0; border-top: 1px solid var(--ws-color-border); height: calc(var(--ws-size-touch) + var(--ws-space-2)); padding-bottom: env(safe-area-inset-bottom); height: calc(var(--ws-size-touch) + var(--ws-space-2) + env(safe-area-inset-bottom)); }
    .angle span { display: none; }
    .angle input { width: 88px; }
  }
</style>
