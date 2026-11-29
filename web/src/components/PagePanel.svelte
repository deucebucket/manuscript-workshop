<script lang="ts">
  import type { Finding } from '../lib/api';
  import { extras } from '../lib/extras';
  import { feat } from '../lib/featurestore.svelte';
  import FindingCard from './FindingCard.svelte';

  // The findings of the open page, and a tab for each extra part of the page (see `PagePart`).
  let { m, page = '', label, findings, parts = {}, tab = $bindable('findings'), onClose }: {
    m: string; page?: string; label: string; findings: Finding[]; parts?: Record<string, unknown[]>;
    tab?: string; onClose: () => void;
  } = $props();
  let reveal = $state(false);
  $effect(() => { page; reveal = false; });
  const shown = $derived(reveal ? findings : findings.filter((f) => !extras.hideFinding(f)));
  const hiddenN = $derived(findings.length - shown.length);
  const tabs = $derived(extras.pageParts.filter((x) => feat.f.views[x.id]));
  const part = $derived(tabs.find((x) => x.id === tab) ?? null);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="sheet" aria-label="Findings of this page" onkeydown={(e) => { if (e.key === 'Escape') onClose(); }}>
  <header>
    <span class="handle" aria-hidden="true"></span>
    <div class="tabs" role="tablist">
      <button type="button" role="tab" aria-selected={!part} class:on={!part} onclick={() => (tab = 'findings')}>Findings ({findings.length})</button>
      {#each tabs as x (x.id)}
        <button type="button" role="tab" aria-selected={tab === x.id} class:on={tab === x.id} onclick={() => (tab = x.id)}>{x.label} ({parts[x.id]?.length ?? 0})</button>
      {/each}
    </div>
    <button type="button" class="close" aria-label="Close the findings of this page" onclick={onClose}>&times;</button>
  </header>
  <div class="scroll">
    {#if extras.pagePanelTop && page}{#await extras.pagePanelTop() then { default: Top }}<Top {m} {page} {label} />{/await}{/if}
    {#if part}
      {#await part.load() then { default: Tab }}<Tab {m} {page} {label} items={parts[part.id] ?? []} />{/await}
    {:else}
      {#if findings.length === 0}<p class="muted">No findings on {label} yet.</p>{/if}
      {#if hiddenN > 0}<p class="muted hidden-note">{hiddenN} finding{hiddenN === 1 ? ' is' : 's are'} hidden for now. <button type="button" class="reveal" onclick={() => (reveal = true)}>Show them</button></p>{/if}
      {#each shown as f (f.key)}<FindingCard {f} />{/each}
      <p class="muted foot">Findings are records added through the agent API. Your own notes are the round markers on the page.</p>
    {/if}
  </div>
</section>

<style>
  .sheet { display: flex; flex-direction: column; background: var(--panel); color: var(--text); min-height: 0; height: 100%; }
  header { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 12px; border-bottom: 1px solid var(--line); position: relative; }
  .handle { position: absolute; top: 4px; left: 50%; width: 40px; height: 4px; border-radius: 2px; background: var(--line); margin-left: -20px; }
  .tabs { flex: 1; display: flex; gap: 6px; margin-top: 6px; }
  .tabs button { min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.9rem; }
  .tabs button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  .close { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .scroll { overflow-y: auto; padding: 10px 12px 24px; flex: 1; display: grid; align-content: start; gap: 8px; overscroll-behavior: contain; }
  .muted { color: var(--muted); }
  .foot { font-size: 0.78rem; }
  .hidden-note { font-size: 0.82rem; margin: 0; }
  .reveal { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; }
  button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
