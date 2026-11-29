<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Command } from '../../lib/commands';
  import { toMenuItem, useCommands } from '../../lib/cmdhost';
  import { fitCount } from '../../lib/overflow';
  import CmdButton from './CmdButton.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  // A one-row toolbar generated from commands. What does not fit folds into "More", last first;
  // `extra` menu entries (views, theme) always live in "More".
  let { commands, ctx, label, pinned = 0, extra = [], align = 'end', lead, trail }: {
    commands: Command<any>[]; ctx: any; label: string; pinned?: number;
    extra?: MenuItem[]; align?: 'start' | 'end'; lead?: Snippet; trail?: Snippet;
  } = $props();
  const host = useCommands<any>();

  let width = $state(0);
  let coarse = $state(typeof matchMedia !== 'undefined' && matchMedia('(pointer: coarse)').matches);
  const btn = $derived(coarse ? 44 : 36);
  const GAP = 4, SEP = 9;
  // Group changes draw a thin separator.
  const widths = $derived(commands.map((c, i) => btn + (i > 0 && commands[i - 1].group !== c.group ? SEP : 0)));
  const count = $derived(width ? fitCount(widths, width - 8, btn + GAP, GAP, pinned) : commands.length);
  const shown = $derived(commands.slice(0, count));
  const folded = $derived(commands.slice(count));
  const more = $derived<MenuItem[]>([
    ...folded.map((c) => toMenuItem(host, c, ctx)),
    ...(folded.length && extra.length ? [{ kind: 'sep' } as MenuItem] : []),
    ...extra,
  ]);
</script>

<div class="bar" role="toolbar" aria-label={label}>
  {@render lead?.()}
  <div class="items" class:start={align === 'start'} bind:clientWidth={width}>
    {#each shown as c, i (c.id)}
      {#if i > 0 && shown[i - 1].group !== c.group}<span class="sep" aria-hidden="true"></span>{/if}
      <CmdButton cmd={c} {ctx} />
    {/each}
    {#if more.length}<Menu items={more} label={folded.length ? 'More tools' : 'More'} icon="dots-three" />{/if}
  </div>
  {@render trail?.()}
</div>

<style>
  .bar { display: flex; align-items: center; gap: var(--ws-space-1); min-width: 0; flex: 1; }
  .items { display: flex; align-items: center; gap: var(--ws-space-1); min-width: 0; flex: 1; justify-content: flex-end; overflow: hidden; padding: 4px; margin: -4px; }
  .items.start { justify-content: flex-start; }
  .sep { width: 1px; height: 20px; margin: 0 2px; background: var(--ws-color-border); flex: none; }
</style>
