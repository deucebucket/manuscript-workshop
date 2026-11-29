<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, onClose, wide = false, children }: { title: string; onClose: () => void; wide?: boolean; children: Snippet } = $props();
  let box: HTMLElement;

  $effect(() => {
    const before = document.activeElement as HTMLElement | null;
    box.querySelector<HTMLElement>('input, button, select, textarea')?.focus();
    return () => before?.focus?.();
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.stopPropagation(); onClose(); }
  }
</script>

<svelte:window onkeydown={onKey} />
<button type="button" class="scrim" aria-label="Close" tabindex="-1" onclick={onClose}></button>
<div class="dlg" class:wide role="dialog" aria-modal="true" aria-label={title} bind:this={box}>
  <header>
    <h2>{title}</h2>
    <button type="button" class="x" aria-label="Close" onclick={onClose}>&times;</button>
  </header>
  <div class="body">{@render children()}</div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 80; border: 0; background: rgba(0, 0, 0, 0.65); backdrop-filter: blur(3px); cursor: default; }
  .dlg {
    position: fixed; z-index: 81; left: 50%; top: 50%; transform: translate(-50%, -50%);
    width: min(560px, calc(100vw - 16px)); max-height: calc(100dvh - 16px); display: flex; flex-direction: column;
    background: var(--panel); color: var(--text); border: 1px solid var(--line); border-radius: 16px;
    box-shadow: 0 18px 50px rgba(0, 0, 0, 0.75); overflow: hidden;
  }
  .dlg.wide { width: min(760px, calc(100vw - 16px)); }
  header { display: flex; align-items: center; padding: 4px 8px 4px 16px; border-bottom: 1px solid var(--line); background: var(--panel-2); }
  h2 { flex: 1; font-size: 1rem; margin: 0; }
  .x { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .body { overflow-y: auto; padding: 14px 16px 16px; display: grid; gap: 12px; overscroll-behavior: contain; }
  .x:focus-visible { outline: 3px solid var(--focus); outline-offset: -2px; }
</style>
