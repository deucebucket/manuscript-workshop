<script lang="ts">
  import { api, type DiscoverAnswer, type DiscoverHit } from '../lib/api';

  let { busy = false, onPick }: { busy?: boolean; onPick: (hit: DiscoverHit) => void } = $props();

  let q = $state('');
  let source = $state('');
  let page = $state(1);
  let answer = $state<DiscoverAnswer | null>(null);
  let searching = $state(false);
  let failed = $state<string | null>(null);

  async function run(p: number) {
    if (!q.trim()) return;
    searching = true; failed = null; page = p;
    try { answer = await api.discover(q.trim(), source || undefined, p); }
    catch (e) { failed = e instanceof Error ? e.message : 'The search failed.'; answer = null; }
    finally { searching = false; }
  }

  const hits = $derived(answer?.sources.flatMap((s) => s.hits) ?? []);
  const errors = $derived(answer?.sources.filter((s) => s.error) ?? []);
</script>

<form class="q" onsubmit={(e) => { e.preventDefault(); run(1); }}>
  <label>Search open collections
    <input type="search" bind:value={q} placeholder="a title, subject or place" autocomplete="off" />
  </label>
  {#if answer && answer.available.length > 1}
    <label>Source
      <select bind:value={source}>
        <option value="">All</option>
        {#each answer.available as s}<option value={s}>{s}</option>{/each}
      </select>
    </label>
  {/if}
  <button type="submit" disabled={searching || !q.trim()}>{searching ? 'Searching...' : 'Search'}</button>
</form>
{#if failed}<p class="err" role="alert">{failed}</p>{/if}
{#each errors as s}<p class="warn">{s.name}: {s.error?.message}</p>{/each}
{#if answer && !hits.length && !failed}<p class="none">Nothing found{errors.length ? ' (some sources could not answer)' : ''}.</p>{/if}
<ul class="hits">
  {#each hits as h (h.manifest_url)}
    <li>
      {#if h.thumbnail}<img src={h.thumbnail} alt="" loading="lazy" referrerpolicy="no-referrer" />{:else}<span class="ph"></span>{/if}
      <div class="meta">
        <strong>{h.title}</strong>
        <small>{[h.institution, h.shelfmark, h.date].filter(Boolean).join(' · ')}</small>
        <small>{h.licence ?? 'No licence stated'} · {h.source}</small>
      </div>
      <button type="button" disabled={busy} onclick={() => onPick(h)}>Add</button>
    </li>
  {/each}
</ul>
{#if answer && hits.length}
  <div class="pager">
    <button type="button" disabled={searching || page <= 1} onclick={() => run(page - 1)}>Previous</button>
    <span>Page {page}</span>
    <button type="button" disabled={searching} onclick={() => run(page + 1)}>Next</button>
  </div>
{/if}

<style>
  .q { display: grid; grid-template-columns: 1fr auto auto; gap: 8px; align-items: end; }
  label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  input, select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; min-height: 48px; padding: 0 10px; box-sizing: border-box; width: 100%; }
  button { min-height: 48px; padding: 0 16px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  button:disabled { opacity: 0.5; cursor: default; }
  .hits { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; max-height: 42dvh; overflow-y: auto; }
  li { display: grid; grid-template-columns: 56px 1fr auto; gap: 10px; align-items: center; padding: 6px; border: 1px solid var(--line); border-radius: 10px; }
  img, .ph { width: 56px; height: 56px; object-fit: cover; border-radius: 6px; background: var(--bg); display: block; }
  .meta { display: grid; gap: 2px; min-width: 0; }
  .meta small { color: var(--muted); overflow-wrap: anywhere; }
  .err { margin: 0; padding: 8px 10px; border-radius: 10px; background: #4a1d12; color: #ffd2c2; font-weight: 600; }
  .warn { margin: 0; padding: 6px 10px; border-radius: 8px; background: #3a2c0f; color: #f3d9a0; font-size: 0.9rem; }
  .none { margin: 0; color: var(--muted); }
  .pager { display: flex; gap: 12px; align-items: center; justify-content: center; }
  button:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
