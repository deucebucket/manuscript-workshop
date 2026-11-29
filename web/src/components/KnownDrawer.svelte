<script lang="ts">
  /** "What's known": collapsed by default; opening it fetches what the record holds about one thing,
   * grouped and cited. Interpretations and prior proposals stay hidden while Fresh eyes is on. */
  import { kbApi, type KbGroups, type KbKnown } from '../lib/kb';
  import { kb } from '../lib/kb.svelte';
  import KbItem from './KbItem.svelte';

  let { kind, value, label = null }: { kind: 'page' | 'symbol' | 'finding' | 'test'; value: string; label?: string | null } = $props();
  let open = $state(false);
  let data = $state<KbKnown | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let reveal = $state(false);
  let loadedFor = '';

  $effect(() => { if (`${kind}:${value}` !== loadedFor) { data = null; open = false; reveal = false; } });

  async function toggle() {
    open = !open;
    const want = `${kind}:${value}`;
    if (open && loadedFor !== want) {
      loading = true; error = null;
      try { data = await kbApi.known(kind, value); loadedFor = want; }
      catch (e) { error = e instanceof Error ? e.message : String(e); }
      finally { loading = false; }
    }
  }
  const hidden = $derived(kb.freshEyes && !reveal);
  const SECTIONS: { key: keyof KbGroups; title: string; interp: boolean }[] = [
    { key: 'measured', title: 'What was measured or tested', interp: false },
    { key: 'symbols', title: 'Reference symbol data', interp: false },
    { key: 'proposals', title: 'What prior researchers proposed (proposals, not findings)', interp: true },
    { key: 'owner', title: 'Owner ideas on file', interp: true },
  ];
  const hiddenCount = $derived(data ? (data.counts.proposals ?? 0) + (data.counts.owner ?? 0) : 0);
</script>

{#if kb.enabled}
  <section class="known" aria-label={`What's known about ${label ?? value}`}>
    <button type="button" class="toggle" aria-expanded={open} onclick={toggle}>
      <span class="chev" aria-hidden="true">{open ? '▾' : '▸'}</span> What's known{label ? ` about ${label}` : ''}
    </button>
    {#if open}
      <div class="body">
        {#if loading}<p class="muted">Looking through the record…</p>{/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        {#if data}
          {#if data.nothing_found}<p class="muted">Nothing found in the record about {label ?? value}.</p>{/if}
          {#each SECTIONS as s}
            {@const items = data.groups[s.key]}
            {#if items.length}
              {#if s.interp && hidden}
                {#if s.key === 'proposals'}
                  <p class="fresh">Fresh eyes is on: {hiddenCount} prior proposal{hiddenCount === 1 ? '' : 's'} and owner idea{hiddenCount === 1 ? '' : 's'} hidden.
                    <button type="button" onclick={() => (reveal = true)}>Show them</button></p>
                {/if}
              {:else}
                <h4>{s.title} <span class="muted">({data.counts[s.key]}{data.counts[s.key] > items.length ? `, first ${items.length}` : ''})</span></h4>
                <ul>{#each items as it (it.cite)}<KbItem {it} />{/each}</ul>
              {/if}
            {/if}
          {/each}
          <p class="muted foot">Each item is a passage from the project's files, with its file and line (or page). Status badges come from the project's own board.</p>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .known { border: 1px solid var(--line); border-radius: 10px; background: var(--panel-2); min-width: 0; }
  .toggle { width: 100%; text-align: left; min-height: 44px; padding: 0 12px; background: none; border: 0; color: var(--text); font: inherit; font-weight: 600; cursor: pointer; border-radius: 10px; }
  .toggle:focus-visible { outline: 3px solid var(--focus); }
  .chev { display: inline-block; width: 1em; }
  .body { padding: 0 10px 10px; display: grid; gap: 8px; }
  h4 { margin: 6px 0 0; font-size: 0.85rem; }
  ul { margin: 0; padding: 0; display: grid; gap: 6px; }
  .muted { color: var(--muted); }
  .foot { font-size: 0.74rem; margin: 0; }
  .fresh { margin: 0; font-size: 0.85rem; border: 1px dashed var(--line); border-radius: 8px; padding: 8px; }
  .fresh button { margin-left: 6px; min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel); color: var(--text); cursor: pointer; font: inherit; }
  .error { color: #e0644f; margin: 0; }
</style>
