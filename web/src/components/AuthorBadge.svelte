<script lang="ts">
  import { authorKind, authorName } from '../lib/authors';
  let { author }: { author: string } = $props();
  const kind = $derived(authorKind(author));
</script>

<span class="badge {kind}" title={author}>
  <span class="glyph" aria-hidden="true"></span>
  <span class="kind">{kind}</span>
  <span class="name">{authorName(author)}</span>
</span>

<style>
  .badge { display: inline-flex; align-items: center; gap: 6px; font-size: 0.85rem; color: var(--text); }
  .glyph { width: 12px; height: 12px; background: var(--c); border: 1px solid var(--ring); flex: none; }
  .human { --c: var(--human); }
  .agent { --c: var(--agent); }
  .model { --c: var(--model); }
  .human .glyph { border-radius: 50%; }
  .agent .glyph { transform: rotate(45deg) scale(0.85); }
  .kind { color: var(--muted); text-transform: uppercase; font-size: 0.7rem; letter-spacing: 0.06em; }
  .name { font-weight: 600; }
</style>
