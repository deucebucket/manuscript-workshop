<script lang="ts">
  import { tick } from 'svelte';
  import { rank, remember } from '../../lib/commands';
  import { shortcutText, useCommands } from '../../lib/cmdhost';
  import Icon from '../ui/Icon.svelte';

  // Ctrl+K / Ctrl+Shift+P: every command that applies here, fuzzy matched on label, keywords and id.
  let { open = $bindable(false), ctx }: { open: boolean; ctx: any } = $props();
  const host = useCommands<any>();
  const KEY = 'ws-recent-commands';
  const loadRecent = (): string[] => { try { const v = JSON.parse(localStorage.getItem(KEY) ?? '[]'); return Array.isArray(v) ? v : []; } catch { return []; } };

  let query = $state('');
  let active = $state(0);
  let recent = $state<string[]>(loadRecent());
  let input: HTMLInputElement | undefined = $state();
  let listEl: HTMLUListElement | undefined = $state();
  let returnTo: HTMLElement | null = null;

  const cmds = $derived(open ? host.registry.visible(ctx).filter((c) => c.palette !== false) : []);
  const order = $derived(rank(cmds.map((c) => ({ id: c.id, label: c.label, keywords: `${c.keywords ?? ''} ${c.group}`, enabled: host.registry.isEnabled(c, ctx) })), query, recent));
  const results = $derived(order.slice(0, 50).map((i) => cmds[i]));

  $effect(() => {
    if (!open) return;
    returnTo = document.activeElement as HTMLElement | null;
    query = ''; active = 0;
    tick().then(() => input?.focus());
  });
  $effect(() => { void query; active = 0; });

  function close() { open = false; tick().then(() => returnTo?.focus?.()); }
  function runAt(i: number) {
    const c = results[i];
    if (!c || !host.registry.isEnabled(c, ctx)) return;
    recent = remember(recent, c.id);
    try { localStorage.setItem(KEY, JSON.stringify(recent)); } catch { /* blocked storage */ }
    open = false;
    returnTo?.focus?.();
    host.run(c.id);
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { e.preventDefault(); active = Math.min(results.length - 1, active + 1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); active = Math.max(0, active - 1); }
    else if (e.key === 'PageDown') { e.preventDefault(); active = Math.min(results.length - 1, active + 8); }
    else if (e.key === 'PageUp') { e.preventDefault(); active = Math.max(0, active - 8); }
    else if (e.key === 'Enter') { e.preventDefault(); runAt(active); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    else return;
    tick().then(() => listEl?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: 'nearest' }));
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={close}></div>
  <div class="pal" role="dialog" aria-modal="true" aria-label="Command palette">
    <div class="search">
      <Icon name="magnifying-glass" size={18} />
      <input bind:this={input} bind:value={query} onkeydown={key} type="text" placeholder="Type a command…"
             role="combobox" aria-expanded="true" aria-controls="ws-palette-list" aria-autocomplete="list"
             aria-activedescendant={results[active] ? `ws-cmd-${active}` : undefined} autocomplete="off" spellcheck="false" />
      <kbd>Esc</kbd>
    </div>
    <ul id="ws-palette-list" role="listbox" aria-label="Commands" bind:this={listEl}>
      {#each results as c, i (c.id)}
        {@const enabled = host.registry.isEnabled(c, ctx)}
        {@const checked = c.checked?.(ctx)}
        {@const sc = shortcutText(host, c)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li id={`ws-cmd-${i}`} data-i={i} role="option" aria-selected={i === active} aria-disabled={!enabled || undefined}
            class:active={i === active} class:off={!enabled} onclick={() => runAt(i)} onpointermove={() => (active = i)}>
          <span class="ic"><Icon name={c.icon} size={18} /></span>
          <span class="lbl">{c.label}</span>
          {#if checked}<span class="state">On</span>{/if}
          <span class="grp">{c.group}</span>
          {#if sc}<kbd>{sc}</kbd>{/if}
        </li>
      {:else}
        <li class="none" role="option" aria-selected="false" aria-disabled="true">No command matches “{query}”.</li>
      {/each}
    </ul>
    <p class="foot"><kbd>↑</kbd> <kbd>↓</kbd> to choose, <kbd>Enter</kbd> to run</p>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 95; background: color-mix(in srgb, var(--ws-color-shadow) 45%, transparent); animation: fade var(--ws-motion-normal) var(--ws-easing-standard); }
  .pal {
    position: fixed; z-index: 96; left: 50%; top: max(var(--ws-space-4), 12vh); transform: translateX(-50%);
    width: min(640px, calc(100vw - 2 * var(--ws-space-4))); max-height: min(560px, 76dvh); display: flex; flex-direction: column;
    border-radius: var(--ws-radius-xl); border: 1px solid var(--ws-color-border); background: var(--ws-color-overlay);
    color: var(--ws-color-text); box-shadow: var(--ws-elevation-3); overflow: hidden;
    animation: rise var(--ws-motion-normal) var(--ws-easing-standard);
  }
  @keyframes fade { from { opacity: 0; } }
  @keyframes rise { from { opacity: 0; transform: translate(-50%, -6px); } }
  .search { display: flex; align-items: center; gap: var(--ws-space-2); padding: var(--ws-space-3) var(--ws-space-4); border-bottom: 1px solid var(--ws-color-border); color: var(--ws-color-text-muted); }
  input { flex: 1; min-width: 0; border: 0; outline: none; background: transparent; color: var(--ws-color-text); font: var(--ws-type-title-weight) var(--ws-type-title-size) / var(--ws-type-title-line) var(--font-ui); }
  input:focus-visible { outline: none; }
  ul { list-style: none; margin: 0; padding: var(--ws-space-1); overflow-y: auto; overscroll-behavior: contain; }
  li { display: flex; align-items: center; gap: var(--ws-space-3); min-height: 36px; padding: 0 var(--ws-space-3); border-radius: var(--ws-radius-md); cursor: pointer; }
  li.active { background: var(--ws-color-selection); box-shadow: inset 2px 0 0 var(--ws-color-accent); }
  li.off { color: var(--ws-color-text-muted); cursor: not-allowed; }
  li.none { color: var(--ws-color-text-muted); cursor: default; }
  .ic { color: var(--ws-color-text-muted); display: grid; place-items: center; }
  .lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .grp, .state { font: var(--ws-type-caption-weight) var(--ws-type-caption-size) / var(--ws-type-caption-line) var(--font-ui); color: var(--ws-color-text-muted); }
  .state { color: var(--ws-color-accent); font-weight: 600; }
  .foot { margin: 0; padding: var(--ws-space-2) var(--ws-space-4); border-top: 1px solid var(--ws-color-border); color: var(--ws-color-text-muted); font-size: var(--ws-type-caption-size); }
  @media (pointer: coarse) { li { min-height: var(--ws-size-touch); } .foot { display: none; } }
</style>
