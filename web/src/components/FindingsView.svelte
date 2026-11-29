<script lang="ts">
  import type { Finding, FindingStatus } from '../lib/api';
  import { groupByTag, matches, STATUS_LABEL } from '../lib/findings';
  import { extras } from '../lib/extras';
  import FindingCard from './FindingCard.svelte';

  let { m, findings, loading }: { m: string; findings: Finding[]; loading: boolean } = $props();
  let q = $state('');
  let status = $state<FindingStatus | ''>('');
  let scope = $state<'all' | 'book' | 'page'>('all');
  let openTag = $state<string | null>(null);

  const shown = $derived(findings.filter((f) => matches(f, q) && (!status || f.data.status === status)
    && (scope === 'all' || (scope === 'book' ? !f.page : !!f.page))));
  const groups = $derived(groupByTag(shown));
  const href = (p: string) => `#/m/${encodeURIComponent(m)}/p/${encodeURIComponent(p)}`;
</script>

<div class="view">
  {#if extras.findingsTop}{#await extras.findingsTop() then { default: Top }}<Top {m} />{/await}{/if}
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
  {#if !loading && findings.length === 0}<p class="muted">No findings for this manuscript yet. Agents add them through the agent API or MCP.</p>{/if}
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
  .group { border-bottom: 1px solid var(--line); }
  .gh { display: flex; justify-content: space-between; width: 100%; min-height: 48px; background: none; border: 0; color: var(--text); font: 600 1rem system-ui, sans-serif; cursor: pointer; padding: 0 4px; }
  .items { display: grid; gap: 8px; padding: 0 0 12px; }
  .gh:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); }
</style>
