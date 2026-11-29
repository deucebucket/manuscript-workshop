<script lang="ts">
  import { isUrl } from './explain';
  /** One concept on one screen: what it is in plain words, where that comes from, what's next to it. */
  import { renderMarkdown } from '../markdown';
  import type { Concept } from './types';

  let { c, all, onOpen }: { c: Concept; all: Concept[]; onOpen: (key: string) => void } = $props();
  const related = $derived((c.data.related ?? []).map((k) => all.find((x) => x.key === k)).filter((x): x is Concept => !!x));
</script>

<article class="concept">
  <h2>{c.data.title}</h2>
  {#if c.data.short}<p class="short">{c.data.short}</p>{/if}
  <div class="md">{@html renderMarkdown(c.data.body)}</div>
  {#if c.data.sources?.length}
    <div class="sources">
      <h3>Where this comes from</h3>
      <ul>
        {#each c.data.sources as s}
          <li>{#if isUrl(s.source)}<a class="src" href={s.source} target="_blank" rel="noopener">{s.text} ↗</a>{:else}{s.text}{#if s.source}{' '}<code>{s.source}</code>{/if}{/if}</li>
        {/each}
      </ul>
    </div>
  {/if}
  {#if related.length}
    <div class="related">
      {#each related as r (r.key)}<button type="button" onclick={() => onOpen(r.key)}>{r.data.title}</button>{/each}
    </div>
  {/if}
</article>

<style>
  .concept { display: grid; gap: 10px; }
  h2 { margin: 0; font-size: 1.35rem; }
  .short { margin: 0; font-size: 1.08rem; line-height: 1.45; color: var(--text); font-weight: 500; }
  .md { line-height: 1.55; }
  .md :global(p) { margin: 0 0 8px; }
  .md :global(code) { font-size: 0.9em; background: var(--panel-2); border-radius: 4px; padding: 0 3px; }
  .sources { border-top: 1px solid var(--line); padding-top: 8px; }
  h3 { margin: 0 0 4px; font-size: 0.85rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.05em; }
  ul { margin: 0; padding-left: 18px; color: var(--muted); font-size: 0.88rem; display: grid; gap: 4px; }
  .related { display: flex; gap: 6px; flex-wrap: wrap; }
  .related button { min-height: 44px; padding: 0 14px; border-radius: 999px; border: 1px dashed var(--line); background: transparent; color: var(--text); font: inherit; cursor: pointer; }
  a { color: var(--accent); }
  .src { display: inline-flex; align-items: center; min-height: 44px; }
  code { overflow-wrap: anywhere; }
</style>
