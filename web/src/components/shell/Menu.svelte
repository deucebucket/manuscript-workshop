<script lang="ts" module>
  import type { IconName } from '../../lib/icons';
  export type MenuItem =
    | { kind: 'item'; id: string; label: string; icon?: IconName; checked?: boolean; radio?: boolean; disabled?: boolean; shortcut?: string; run: () => void }
    | { kind: 'sep' }
    | { kind: 'heading'; label: string };
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import Icon from '../ui/Icon.svelte';
  import { menuWidth, placeMenu } from '../../lib/menupos';

  // The menu lives on <body>: a toolbar with a backdrop filter or transform would otherwise become the
  // containing block of its fixed position and push the menu off screen.
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy() { node.remove(); } };
  }

  // A menu button: arrow keys move, Enter or Space runs, Escape closes and returns focus.
  let { items, label, icon = 'dots-three', text = null, align = 'end', pressed = false }: {
    items: MenuItem[]; label: string; icon?: IconName; text?: string | null; align?: 'start' | 'end'; pressed?: boolean;
  } = $props();

  let open = $state(false);
  let btn: HTMLButtonElement;
  let list: HTMLDivElement | undefined = $state();
  let pos = $state({ top: 0, left: 0, maxH: 400, w: 280 });
  const uid = `m${Math.random().toString(36).slice(2, 8)}`;

  async function place() {
    if (!btn) return;
    const vp = { w: innerWidth, h: innerHeight };
    // Natural width of the labels (the list is `max-content` wide), then the clamp to the viewport.
    const w = list ? menuWidth(list.scrollWidth, vp.w) : 280;
    pos = { ...placeMenu(btn.getBoundingClientRect(), vp, w, align), w };
  }
  async function show(focusLast = false) {
    await place();
    open = true;
    await tick();
    await place();
    const els = entries();
    (focusLast ? els.at(-1) : els[0])?.focus();
  }
  function hide(refocus = true) { open = false; if (refocus) btn?.focus(); }
  const entries = () => [...(list?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not([aria-disabled="true"])') ?? [])];

  function keyOnList(e: KeyboardEvent) {
    const els = entries();
    const i = els.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'ArrowDown') { e.preventDefault(); els[(i + 1) % els.length]?.focus(); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); els[(i - 1 + els.length) % els.length]?.focus(); }
    else if (e.key === 'Home') { e.preventDefault(); els[0]?.focus(); }
    else if (e.key === 'End') { e.preventDefault(); els.at(-1)?.focus(); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); hide(); }
    else if (e.key === 'Tab') hide(false);
  }
  function pick(it: MenuItem) {
    if (it.kind !== 'item' || it.disabled) return;
    hide();
    it.run();
  }
</script>

<svelte:window onpointerdown={(e) => { if (open && !list?.contains(e.target as Node) && !btn.contains(e.target as Node)) hide(false); }}
               onresize={() => open && hide(false)} />

<button type="button" class={text ? 'ws-btn ghost' : 'ws-icon ghost'} bind:this={btn} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? uid : undefined}
        aria-label={text ? undefined : label} title={label} aria-pressed={pressed || undefined}
        onclick={() => (open ? hide() : show())}
        onkeydown={(e) => { if (e.key === 'ArrowDown') { e.preventDefault(); show(); } else if (e.key === 'ArrowUp') { e.preventDefault(); show(true); } }}>
  <Icon name={icon} />{#if text}<span>{text}</span>{/if}
</button>
{#if open}
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="menu" id={uid} role="menu" aria-label={label} tabindex="-1" bind:this={list} onkeydown={keyOnList} use:portal
       style:width={`${pos.w}px`} style:top={`${pos.top}px`} style:left={`${pos.left}px`} style:max-height={`${pos.maxH}px`}>
    {#each items as it, i (i)}
      {#if it.kind === 'sep'}<div class="sep" role="separator"></div>
      {:else if it.kind === 'heading'}<div class="heading" role="presentation">{it.label}</div>
      {:else}
        <button type="button" class="item" tabindex="-1"
                role={it.checked === undefined ? 'menuitem' : it.radio ? 'menuitemradio' : 'menuitemcheckbox'}
                aria-checked={it.checked === undefined ? undefined : it.checked} aria-disabled={it.disabled || undefined}
                onclick={() => pick(it)}>
          <span class="ic">{#if it.icon}<Icon name={it.icon} size={18} />{/if}</span>
          <span class="lbl">{it.label}</span>
          {#if it.checked}<span class="chk"><Icon name="check" size={16} /></span>{/if}
          {#if it.shortcut}<kbd>{it.shortcut}</kbd>{/if}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .menu {
    position: fixed; z-index: 90; min-width: 220px; max-width: calc(100vw - 16px); overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; box-sizing: border-box;
    padding: var(--ws-space-1); border-radius: var(--ws-radius-lg); border: 1px solid var(--ws-color-border);
    background: var(--ws-color-overlay); color: var(--ws-color-text); box-shadow: var(--ws-elevation-3);
    animation: pop var(--ws-motion-fast) var(--ws-easing-standard);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px); } }
  .item {
    display: flex; align-items: center; gap: var(--ws-space-2); width: 100%; min-height: 32px; padding: 0 var(--ws-space-2);
    border: 0; border-radius: var(--ws-radius-md); background: transparent; color: inherit; text-align: left; cursor: pointer;
    font: var(--ws-type-body-weight) var(--ws-type-body-size) / var(--ws-type-body-line) var(--font-ui);
  }
  .item:hover, .item:focus-visible { background: var(--ws-color-hover); outline: none; }
  .item:focus-visible { box-shadow: inset 0 0 0 var(--ws-focus-width) var(--ws-color-focus); }
  .item[aria-disabled='true'] { color: var(--ws-color-text-muted); cursor: not-allowed; }
  .ic { width: 18px; display: grid; place-items: center; color: var(--ws-color-text-muted); }
  .lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chk { color: var(--ws-color-accent); }
  .sep { height: 1px; margin: var(--ws-space-1) 0; background: var(--ws-color-border); }
  .heading { padding: var(--ws-space-2) var(--ws-space-2) var(--ws-space-1); font: var(--ws-type-caption-weight) var(--ws-type-caption-size) / var(--ws-type-caption-line) var(--font-ui); color: var(--ws-color-text-muted); text-transform: uppercase; letter-spacing: 0.04em; }
  @media (pointer: coarse) { .item { min-height: var(--ws-size-touch); } }
</style>
