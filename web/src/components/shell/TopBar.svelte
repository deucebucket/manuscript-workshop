<script lang="ts">
  import type { AppCtx } from '../../lib/appcommands';
  import { toMenuItem, useCommands } from '../../lib/cmdhost';
  import CmdButton from './CmdButton.svelte';
  import type { MenuItem } from './Menu.svelte';
  import Toolbar from './Toolbar.svelte';
  import Icon from '../ui/Icon.svelte';

  // One row on every screen: library, page turns and title on the left, the page's panels on the
  // right (folding into "More" when narrow), then the command palette and the live-update light.
  let { ctx, title, sub = null, connected }: { ctx: AppCtx; title: string; sub?: string | null; connected: boolean } = $props();
  const host = useCommands<AppCtx>();
  const get = (id: string) => host.registry.get(id);
  const vis = (id: string) => { const c = get(id); return c && (c.when?.(ctx) ?? true) ? c : null; };

  const top = $derived(host.registry.visible(ctx, 'top'));
  const section = (heading: string, ids: string[] | null, place?: 'views'): MenuItem[] => {
    const cmds = place ? host.registry.visible(ctx, place) : (ids ?? []).map(vis).filter((c) => !!c);
    return cmds.length ? [{ kind: 'heading', label: heading }, ...cmds.map((c) => toMenuItem(host, c!, ctx))] : [];
  };
  const extra = $derived<MenuItem[]>([
    ...section('Views', null, 'views'),
    ...section('Manuscript', ['library.add', 'library.add_text', 'library.remove', 'app.install']),
    ...section('Appearance', ['theme.system', 'theme.light', 'theme.dark']),
    ...section('Help', ['palette.open', 'help.shortcuts']),
  ]);
  const prev = $derived(vis('page.prev'));
  const next = $derived(vis('page.next'));
  const back = $derived(vis('view.open.page'));
</script>

<header class="top">
  <CmdButton cmd={get('view.show.library')!} {ctx} />
  {#if prev}<CmdButton cmd={prev} {ctx} />{:else if back}<CmdButton cmd={back} {ctx} />{/if}
  <h1 class="title"><span class="name">{title}</span>{#if sub}<span class="sub">{sub}</span>{/if}</h1>
  {#if next}<CmdButton cmd={next} {ctx} />{/if}
  <Toolbar commands={top} {ctx} label="Page tools" {extra} />
  <button type="button" class="ws-icon ghost palette" aria-label="Command palette" title="Command palette (Ctrl+K)" aria-keyshortcuts="Control+K"
          onclick={() => host.run('palette.open')}><Icon name="command" /></button>
  <span class="live" class:off={!connected} role="status" title={connected ? 'Live updates on' : 'Live updates reconnecting'}>
    <span class="sr-only">{connected ? 'Live updates on' : 'Live updates reconnecting'}</span></span>
</header>

<style>
  .top {
    display: flex; align-items: center; gap: var(--ws-space-1); min-width: 0; box-sizing: border-box;
    height: calc(var(--ws-size-toolbar) + var(--ws-space-2)); padding: 0 var(--ws-space-2);
    padding-top: env(safe-area-inset-top); height: calc(var(--ws-size-toolbar) + var(--ws-space-2) + env(safe-area-inset-top));
    background: var(--ws-color-surface); border-bottom: 1px solid var(--ws-color-border); z-index: 20;
  }
  .title { display: flex; align-items: baseline; gap: var(--ws-space-2); min-width: 72px; flex: 0 1 auto; margin: 0 var(--ws-space-1); overflow: hidden; white-space: nowrap; }
  .name { font: var(--ws-type-title-weight) var(--ws-type-title-size) / var(--ws-type-title-line) var(--font-ui); overflow: hidden; text-overflow: ellipsis; }
  .sub { font: var(--ws-type-caption-weight) var(--ws-type-caption-size) / var(--ws-type-caption-line) var(--font-ui); color: var(--ws-color-text-muted); }
  .live { width: 8px; height: 8px; border-radius: 50%; background: var(--ws-color-success); flex: none; margin: 0 var(--ws-space-1); }
  .live.off { background: var(--ws-color-danger); }
  @media (max-width: 599px) { .sub { display: none; } .palette { display: none; } }
</style>
