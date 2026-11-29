<script lang="ts">
  import { citeHref, STATUS_HELP, STATUS_TEXT, TYPE_TEXT, type KbItem } from '../lib/kb';
  import { kb } from '../lib/kb.svelte';

  let { it, n = null }: { it: KbItem; n?: number | null } = $props();
  let more = $state(false);
  const href = $derived(citeHref(it, kb.info?.source_base ?? null));
  const text = $derived(it.snippet || it.excerpt || '');
  // The heading path starts with the document title; show only the part below it.
  const sub = $derived.by(() => {
    const h = it.heading ?? '';
    const rest = h.startsWith(it.title) ? h.slice(it.title.length).replace(/^\s*>\s*/, '') : h;
    return rest && rest !== it.title ? rest : '';
  });
  const when = $derived(it.year ? `year ${it.year}` : it.date ? it.date : null);
</script>

<li class="item" class:proposal={/proposal/i.test(it.label ?? '')}>
  <div class="badges">
    {#if n !== null}<span class="n">[{n}]</span>{/if}
    <span class="type">{TYPE_TEXT[it.type] ?? it.type}</span>
    {#if it.status}<span class="st st-{it.status}" title={STATUS_HELP[it.status]}>{STATUS_TEXT[it.status]}</span>{/if}
    {#if it.label}<span class="label">{it.label}</span>{/if}
    {#if it.round}<span class="muted">round {it.round}</span>{/if}
    {#if when}<span class="muted">{when}</span>{/if}
  </div>
  <p class="title">{it.title}{#if sub}<span class="muted"> · {sub}</span>{/if}</p>
  <p class="snip" class:clip={!more}>{text}</p>
  {#if text.length > 220}<button type="button" class="more" onclick={() => (more = !more)}>{more ? 'Less' : 'More'}</button>{/if}
  <p class="cite">
    {#if href}<a href={href} target="_blank" rel="noopener noreferrer">{it.cite}</a>{:else}<code>{it.cite}</code>{/if}
    {#if it.plan}<span class="muted"> · plan: <code>{it.plan}</code></span>{/if}
    {#if it.status_src}<span class="muted" title="Where the status badge was read from"> · status from <code>{it.status_src}</code></span>{/if}
  </p>
</li>

<style>
  .item { list-style: none; border: 1px solid var(--line); border-radius: 10px; padding: 8px 10px; background: var(--bg); display: grid; gap: 4px; min-width: 0; }
  .item.proposal { border-style: dashed; background: color-mix(in srgb, #8fb3ff 6%, var(--bg)); }
  .badges { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; font-size: 0.72rem; }
  .type, .label { border: 1px solid var(--line); border-radius: 6px; padding: 1px 6px; color: var(--muted); }
  .label { border-color: #8fb3ff; color: #8fb3ff; }
  .n { font-weight: 700; }
  .st { --c: #7aa7c7; text-transform: uppercase; letter-spacing: 0.04em; color: #111; background: var(--c); border-radius: 6px; padding: 1px 6px; font-weight: 700; }
  .st-certified { --c: #5fd38d; } .st-candidate { --c: var(--accent); } .st-blind { --c: #b8b8b8; } .st-rejected { --c: #e0644f; } .st-exploratory { --c: #7aa7c7; }
  .title { margin: 0; font-weight: 600; font-size: 0.88rem; overflow-wrap: anywhere; }
  .snip { margin: 0; font-size: 0.85rem; line-height: 1.45; overflow-wrap: anywhere; white-space: pre-line; }
  .snip.clip { display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .more { justify-self: start; background: none; border: 0; color: var(--focus); padding: 4px 0; min-height: 32px; cursor: pointer; font: inherit; font-size: 0.8rem; }
  .cite { margin: 0; font-size: 0.75rem; overflow-wrap: anywhere; }
  .cite a { color: var(--focus); }
  code { font-size: 0.72rem; }
  .muted { color: var(--muted); }
</style>
