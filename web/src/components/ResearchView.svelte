<script lang="ts">
  import type { Finding, FindingStatus } from '../lib/api';
  import { groupByTag, matches, STATUS_LABEL } from '../lib/research';
  import FindingCard from './FindingCard.svelte';
  import IdeaCheck from './IdeaCheck.svelte';
  import KnownDrawer from './KnownDrawer.svelte';
  import { kb, setFreshEyes } from '../lib/kb.svelte';

  let { m, findings, loading }: { m: string; findings: Finding[]; loading: boolean } = $props();
  let q = $state('');
  let status = $state<FindingStatus | ''>('');
  let scope = $state<'all' | 'book' | 'page'>('all');
  let openTag = $state<string | null>(null);

  const shown = $derived(findings.filter((f) => matches(f, q) && (!status || f.data.status === status)
    && (scope === 'all' || (scope === 'book' ? !f.page : !!f.page))));
  const groups = $derived(groupByTag(shown));
  let symbol = $state('');
  let symbolShown = $state('');
  const href = (p: string) => `#/m/${encodeURIComponent(m)}/p/${encodeURIComponent(p)}`;
</script>

<div class="view">
  {#if kb.enabled}
    <section class="kbbox">
      <IdeaCheck />
      <form class="sym" onsubmit={(e) => { e.preventDefault(); symbolShown = symbol.trim(); }}>
        <input type="search" bind:value={symbol} maxlength="200" placeholder="Look up a symbol or sign, e.g. sign of four" aria-label="Look up a symbol" />
        <button type="submit" disabled={!symbol.trim()}>Look up</button>
      </form>
      {#if symbolShown}{#key symbolShown}<KnownDrawer kind="symbol" value={symbolShown} label={symbolShown} />{/key}{/if}
      <label class="fresh"><input type="checkbox" checked={kb.freshEyes} onchange={(e) => setFreshEyes(e.currentTarget.checked)} /> Fresh eyes <span class="muted">(hide prior proposals and interpretations until I ask)</span></label>
    </section>
  {/if}
  <div class="bar">
    <input type="search" bind:value={q} placeholder="Search findings" aria-label="Search findings" />
    <select bind:value={status} aria-label="Status">
      <option value="">Any status</option>
      {#each Object.entries(STATUS_LABEL) as [k, v]}<option value={k}>{v}</option>{/each}
    </select>
    <select bind:value={scope} aria-label="Scope">
      <option value="all">Book + pages</option><option value="book">Whole book</option><option value="page">Page findings</option>
    </select>
  </div>
  <p class="muted count">{loading ? 'Loading…' : `${shown.length} of ${findings.length} findings in ${groups.length} groups`}</p>
  {#if !loading && findings.length === 0}<p class="muted">No research findings for this manuscript yet. Agents add them through the agent API or MCP.</p>{/if}
  {#each groups as [tag, items] (tag)}
    <section class="group">
      <button type="button" class="gh" aria-expanded={openTag === tag || !!q} onclick={() => (openTag = openTag === tag ? null : tag)}>
        <span>#{tag}</span><span class="muted">{items.length}</span>
      </button>
      {#if openTag === tag || q}
        <div class="items">{#each items as f (f.key)}<FindingCard {f} pageHref={f.page ? href(f.page) : null} />{/each}</div>
      {/if}
    </section>
  {/each}
</div>

<style>
  .view { height: 100%; overflow-y: auto; padding: 12px 16px 32px; box-sizing: border-box; max-width: 980px; margin: 0 auto; }
  .bar { display: flex; gap: 8px; flex-wrap: wrap; position: sticky; top: -12px; background: var(--bg); padding: 8px 0; z-index: 1; }
  input, select { font: inherit; color: var(--text); background: var(--panel); border: 1px solid var(--line); border-radius: 10px; min-height: 44px; padding: 0 10px; }
  input { flex: 1 1 220px; }
  .muted { color: var(--muted); }
  .count { font-size: 0.85rem; }
  .kbbox { display: grid; gap: 8px; border: 1px solid var(--line); border-radius: 12px; padding: 10px; margin-bottom: 8px; background: var(--panel); }
  .sym { display: flex; gap: 6px; }
  .sym input { flex: 1 1 auto; min-width: 0; }
  .sym button { min-height: 44px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; cursor: pointer; }
  .fresh { display: flex; gap: 8px; align-items: center; min-height: 40px; font-size: 0.88rem; }
  .fresh input { min-height: 0; width: 20px; height: 20px; flex: none; }
  .group { border-bottom: 1px solid var(--line); }
  .gh { display: flex; justify-content: space-between; width: 100%; min-height: 48px; background: none; border: 0; color: var(--text); font: 600 1rem system-ui, sans-serif; cursor: pointer; padding: 0 4px; }
  .items { display: grid; gap: 8px; padding: 0 0 12px; }
  .gh:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); }
</style>
