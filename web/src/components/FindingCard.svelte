<script lang="ts">
  import type { Finding } from '../lib/api';
  import { renderMarkdown } from '../lib/markdown';
  import { STATUS_LABEL } from '../lib/research';
  import AuthorBadge from './AuthorBadge.svelte';
  import KnownDrawer from './KnownDrawer.svelte';

  let { f, pageHref = null, open = false }: { f: Finding; pageHref?: string | null; open?: boolean } = $props();
  let expanded = $state(false);
  $effect(() => { if (open) expanded = true; });
  const isUrl = (s: string) => /^https?:\/\//.test(s);
  // Notes from outside this project get their own look and label.
  const origin = $derived(f.data.tags.includes('prior-research') ? 'prior research' : f.data.tags.includes('later-writing') ? 'later writing'
    : f.data.tags.includes('owner-observation') ? "owner's observation" : f.data.tags.includes('idea') ? 'idea' : null);
  const approx = $derived(f.data.tags.includes('page-approximate'));
</script>

<article class="card s-{f.data.status}" class:external={origin === 'prior research' || origin === 'later writing'}>
  <button type="button" class="head" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
    {#if origin}<span class="origin">{origin}</span>{/if}
    <span class="status">{STATUS_LABEL[f.data.status]}</span>
    <span class="title">{f.data.title}</span>
  </button>
  <div class="sub">
    <AuthorBadge author={f.author} />
    {#if f.page && pageHref}<a href={pageHref}>page {f.page}</a>{:else if f.page}<span>page {f.page}</span>{:else}<span class="muted">whole manuscript</span>{/if}
    {#if approx}<span class="approx" title="Placed on this page approximately (the source names a panel or composite plate)">&asymp; approx.</span>{/if}
    {#if f.data.round}<span class="muted">round {f.data.round}</span>{/if}
    {#each f.data.tags as t}<span class="tag">#{t}</span>{/each}
    {#if f.version > 1}<span class="muted">v{f.version}</span>{/if}
  </div>
  {#if expanded}
    <div class="md">{@html renderMarkdown(f.data.body)}</div>
    {#if f.data.source}
      <p class="src">Source: {#if isUrl(f.data.source)}<a href={f.data.source} target="_blank" rel="noopener noreferrer">{f.data.source.replace(/^https?:\/\/[^/]+\//, '')}</a>{:else}<code>{f.data.source}</code>{/if}</p>
    {/if}
    <div class="known">
      {#if /^round-[0-9]+[a-z]?$/.test(f.key)}<KnownDrawer kind="test" value={f.key.slice(6)} label={`round ${f.key.slice(6)}`} />
      {:else}<KnownDrawer kind="finding" value={f.data.title.slice(0, 300)} label="this finding" />{/if}
    </div>
  {/if}
</article>

<style>
  .card { --c: var(--muted); border: 1px solid var(--line); border-left: 4px solid var(--c); border-radius: 10px; padding: 8px 10px; background: var(--bg); }
  .s-supported { --c: #5fd38d; } .s-not_supported { --c: #e0644f; } .s-open_lead { --c: var(--accent); } .s-mixed { --c: #c9a0ff; } .s-info { --c: #7aa7c7; }
  .head { display: flex; gap: 8px; align-items: baseline; width: 100%; text-align: left; background: none; border: 0; color: var(--text); padding: 4px 0; cursor: pointer; font: inherit; min-height: 36px; }
  .status { flex: none; font-size: 0.68rem; text-transform: uppercase; letter-spacing: 0.05em; color: #111; background: var(--c); border-radius: 6px; padding: 2px 6px; }
  .title { font-weight: 600; }
  .card.external { border-style: dashed; border-left-style: solid; background: color-mix(in srgb, #8fb3ff 6%, var(--bg)); }
  .origin { flex: none; font-size: 0.68rem; text-transform: uppercase; letter-spacing: 0.05em; border: 1px solid #8fb3ff; color: #8fb3ff; border-radius: 6px; padding: 1px 6px; }
  .sub { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; font-size: 0.78rem; margin-top: 2px; }
  .tag { color: var(--muted); }
  .approx { font-size: 0.72rem; color: var(--accent); border: 1px dotted var(--accent); border-radius: 6px; padding: 0 4px; }
  .muted { color: var(--muted); }
  a { color: var(--focus); }
  .md { font-size: 0.9rem; overflow-wrap: anywhere; }
  .md :global(p) { margin: 0.45em 0; line-height: 1.5; }
  .md :global(.md-table) { overflow-x: auto; }
  .md :global(table) { border-collapse: collapse; font-size: 0.8rem; }
  .md :global(td), .md :global(th) { border: 1px solid var(--line); padding: 3px 6px; }
  .md :global(a) { color: var(--focus); }
  .src { font-size: 0.8rem; margin: 6px 0 0; overflow-wrap: anywhere; }
  .known { margin-top: 8px; }
  .head:focus-visible { outline: 3px solid var(--focus); }
</style>
