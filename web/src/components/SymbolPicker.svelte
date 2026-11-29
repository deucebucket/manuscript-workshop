<script lang="ts">
  import { filterPickerSymbols, type PickerSymbol } from '../lib/symbol-picker';

  let {
    items,
    valueKey = null,
    query = $bindable(''),
    placeholder = 'Find symbol (p, sh, @150…)',
    ariaLabel = 'Pick symbol',
    emptyText = 'No matching symbols.',
    testId = 'symbol-picker',
    maxResults = 80,
    onSelect,
    onClear = null,
  }: {
    items: PickerSymbol[];
    valueKey?: string | null;
    query?: string;
    placeholder?: string;
    ariaLabel?: string;
    emptyText?: string;
    testId?: string;
    maxResults?: number;
    onSelect: (item: PickerSymbol) => void;
    onClear?: (() => void) | null;
  } = $props();

  let open = $state(false);
  let active = $state(0);
  let wrapEl: HTMLElement | undefined = $state();
  let inputEl: HTMLInputElement | undefined = $state();
  let listEl: HTMLElement | undefined = $state();

  const matches = $derived(filterPickerSymbols(items, query, maxResults));
  const selectedItem = $derived(valueKey ? items.find((i) => i.key === valueKey) ?? null : null);
  const listId = `sp-list-${Math.random().toString(36).slice(2, 8)}`;

  $effect(() => {
    void query;
    void matches.length;
    if (active >= matches.length) active = 0;
  });

  $effect(() => {
    if (!open || !listEl) return;
    const row = listEl.querySelector(`[data-sp-idx="${active}"]`) as HTMLElement | null;
    row?.scrollIntoView({ block: 'nearest' });
  });

  function choose(item: PickerSymbol) {
    onSelect(item);
    open = false;
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (!open) { open = true; active = 0; return; }
      if (matches.length) active = (active + 1) % matches.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (!open) { open = true; active = Math.max(0, matches.length - 1); return; }
      if (matches.length) active = (active - 1 + matches.length) % matches.length;
    } else if (e.key === 'Home' && open && matches.length) {
      e.preventDefault();
      active = 0;
    } else if (e.key === 'End' && open && matches.length) {
      e.preventDefault();
      active = matches.length - 1;
    } else if (e.key === 'Enter') {
      if (open && matches[active]) {
        e.preventDefault();
        choose(matches[active]);
      } else if (query.trim() && matches[0]) {
        e.preventDefault();
        choose(matches[0]);
      }
    } else if (e.key === 'Escape') {
      if (open) { e.preventDefault(); open = false; }
      else if (query) { e.preventDefault(); query = ''; onClear?.(); }
    }
  }

  function onWindowPointerDown(e: PointerEvent) {
    if (!open || !wrapEl) return;
    if (!wrapEl.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} />

<div class="sp-wrap" bind:this={wrapEl} data-test={testId}>
  <div class="sp-box" class:open>
    {#if selectedItem?.thumbUrl && !query}
      <img class="sp-cur" src={selectedItem.thumbUrl} alt="" width="20" height="20" draggable="false" />
    {/if}
    <input
      bind:this={inputEl}
      type="search"
      role="combobox"
      aria-label={ariaLabel}
      aria-expanded={open}
      aria-controls={listId}
      aria-autocomplete="list"
      aria-activedescendant={open && matches[active] ? `${listId}-opt-${active}` : undefined}
      {placeholder}
      data-test={`${testId}-input`}
      bind:value={query}
      onfocus={() => (open = true)}
      oninput={() => { open = true; active = 0; }}
      onkeydown={onKeydown}
    />
    {#if query}
      <button type="button" class="sp-clr" aria-label="Clear search" onclick={() => { query = ''; onClear?.(); inputEl?.focus(); }}>✕</button>
    {/if}
    <button
      type="button"
      class="sp-toggle"
      aria-label={open ? 'Close symbol list' : 'Browse symbols'}
      data-test={`${testId}-toggle`}
      onclick={() => { open = !open; if (open) inputEl?.focus(); }}
    >
      <span class="sp-ct">{matches.length}</span>
      <span class="sp-caret" aria-hidden="true">{open ? '▴' : '▾'}</span>
    </button>
  </div>

  {#if open}
    <div id={listId} class="sp-menu" role="listbox" aria-label={ariaLabel} data-test={`${testId}-menu`}>
      <div class="sp-list" bind:this={listEl}>
        {#if matches.length === 0}
          <p class="sp-empty">{emptyText}</p>
        {:else}
          {#each matches as it, i (it.key)}
            <button
              id={`${listId}-opt-${i}`}
              type="button"
              role="option"
              data-sp-idx={i}
              aria-selected={it.key === valueKey}
              class="sp-opt"
              class:active={i === active}
              class:picked={it.key === valueKey}
              onmouseenter={() => (active = i)}
              onclick={() => choose(it)}
            >
              <span class="sp-thumb">
                {#if it.thumbUrl}
                  <img src={it.thumbUrl} alt="" loading="lazy" decoding="async" draggable="false" />
                {:else}
                  <span class="sp-fallback">{it.label.slice(0, 3)}</span>
                {/if}
              </span>
              <span class="sp-info">
                <strong class="sp-lbl">{it.label}</strong>
                {#if it.subtitle}<small class="sp-sub">{it.subtitle}</small>{/if}
              </span>
              {#if it.badge}
                <span class={`sp-badge ${it.badgeTone ?? 'muted'}`}>{it.badge}</span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
      {#if matches.length > 6}
        <div class="sp-foot">
          <span>↑↓ navigate · Enter pick</span>
          <span>{matches.length}{items.length > matches.length ? ` of ${items.length}` : ''} shown</span>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .sp-wrap { position: relative; min-width: 0; width: 100%; }
  .sp-box {
    display: flex; align-items: center; gap: 5px; min-height: 36px;
    border-radius: 9px; border: 1px solid var(--line); background: var(--bg);
    padding: 0 5px 0 7px; box-sizing: border-box; min-width: 0;
  }
  .sp-box:focus-within, .sp-box.open { border-color: var(--accent); }
  .sp-cur {
    width: 20px; height: 20px; object-fit: contain; background: var(--paper, #fbf6ea);
    border-radius: 4px; flex: none; padding: 1px;
  }
  .sp-box input {
    flex: 1 1 0; min-width: 0; border: 0; background: transparent; color: var(--text);
    font: inherit; font-size: 0.85rem; min-height: 32px; outline: none; padding: 0;
  }
  .sp-clr {
    border: 0; background: transparent; color: var(--muted); cursor: pointer;
    font-size: 0.82rem; padding: 3px 4px; line-height: 1; flex: none;
  }
  .sp-clr:hover { color: var(--text); }
  .sp-toggle {
    display: inline-flex; align-items: center; gap: 3px; border: 0; border-radius: 6px;
    background: var(--panel-2); color: var(--muted); padding: 3px 6px; font: inherit;
    font-size: 0.72rem; cursor: pointer; flex: none; white-space: nowrap;
  }
  .sp-toggle:hover { color: var(--text); }
  .sp-ct { font-weight: 700; }
  .sp-caret { font-size: 0.7rem; }

  .sp-menu {
    position: absolute; left: 0; top: calc(100% + 4px); z-index: 65;
    width: max(100%, min(320px, calc(100vw - 24px)));
    max-width: calc(100vw - 20px);
    max-height: min(56vh, 380px);
    display: flex; flex-direction: column;
    background: var(--panel); border: 1px solid var(--line); border-radius: 11px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.58); overflow: hidden;
  }
  .sp-list {
    flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain;
    padding: 4px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 2px; align-content: start;
  }
  .sp-empty { margin: 0; padding: 12px 10px; color: var(--muted); font-size: 0.82rem; text-align: center; }
  .sp-opt {
    width: 100%; display: flex; align-items: center; gap: 8px; padding: 5px 7px;
    border: 1px solid transparent; border-radius: 8px; background: transparent;
    color: var(--text); font: inherit; text-align: left; cursor: pointer; min-width: 0;
  }
  .sp-opt.active { background: var(--panel-2); border-color: var(--line); }
  .sp-opt.picked { border-color: var(--accent); background: rgba(210, 149, 42, 0.14); }
  .sp-thumb {
    width: 30px; height: 30px; flex: none; display: grid; place-items: center;
    background: var(--paper, #fbf6ea); border-radius: 6px; border: 1px solid var(--line); overflow: hidden;
  }
  .sp-thumb img { width: 26px; height: 26px; object-fit: contain; pointer-events: none; }
  .sp-fallback { font-size: 0.72rem; font-weight: 700; color: #1d150b; }
  .sp-info { flex: 1 1 0; min-width: 0; display: grid; gap: 1px; }
  .sp-lbl { font-size: 0.86rem; line-height: 1.15; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sp-sub { font-size: 0.7rem; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sp-badge {
    flex: none; font-size: 0.72rem; font-weight: 700; padding: 2px 6px;
    border-radius: 999px; background: var(--panel-2); color: var(--muted); white-space: nowrap;
  }
  .sp-badge.ok { background: rgba(74, 175, 98, 0.2); color: #8ee5a4; }
  .sp-badge.bad { background: rgba(216, 86, 62, 0.22); color: #ffb2a3; }
  .sp-badge.accent { background: var(--accent); color: var(--on-accent); }
  .sp-foot {
    flex: none; display: flex; justify-content: space-between; gap: 8px;
    padding: 4px 8px; border-top: 1px solid var(--line); background: var(--panel-2);
    font-size: 0.68rem; color: var(--muted);
  }
</style>
