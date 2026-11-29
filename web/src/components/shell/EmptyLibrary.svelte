<script lang="ts">
  import Icon from '../ui/Icon.svelte';

  // First run: nothing in the library yet.
  let { canAdd, onAdd }: { canAdd: boolean; onAdd: () => void } = $props();
</script>

<section class="empty" aria-labelledby="ws-empty-title">
  <span class="art" aria-hidden="true"><Icon name="books" size={40} /></span>
  <h2 id="ws-empty-title">Add your first manuscript</h2>
  {#if canAdd}
    <p>Bring in page images from a folder, a zip or a PDF, or paste a link to an IIIF manifest or a library's viewer page. Pages appear here while they import.</p>
    <button type="button" class="ws-btn primary big" onclick={onAdd}><Icon name="upload-simple" size={18} /> Add a manuscript</button>
    <ul class="ways">
      <li><Icon name="upload-simple" size={16} /> Drop files or a folder anywhere in the Add window</li>
      <li><Icon name="file-text" size={16} /> Add a transcription later, page by page or all at once</li>
    </ul>
  {:else}
    <p>This server has no manuscripts yet. Whoever runs it can add one with <code>ws import &lt;folder, zip, PDF or link&gt;</code>.</p>
  {/if}
</section>

<style>
  .empty { position: absolute; inset: 0; display: grid; align-content: center; justify-items: center; gap: var(--ws-space-3); padding: var(--ws-space-6) var(--ws-space-4); text-align: center; overflow-y: auto; }
  .art { display: grid; place-items: center; width: 80px; height: 80px; border-radius: var(--ws-radius-xl); background: var(--ws-color-surface); border: 1px solid var(--ws-color-border); color: var(--ws-color-accent); }
  h2 { margin: var(--ws-space-2) 0 0; font: var(--ws-type-heading-weight) var(--ws-type-heading-size) / var(--ws-type-heading-line) var(--font-ui); }
  p { margin: 0; max-width: 46ch; color: var(--ws-color-text-muted); }
  .big { min-height: 44px; padding: 0 var(--ws-space-5); font-size: var(--ws-type-title-size); }
  .ways { list-style: none; margin: var(--ws-space-2) 0 0; padding: 0; display: grid; gap: var(--ws-space-2); color: var(--ws-color-text-muted); font-size: var(--ws-type-caption-size); }
  .ways li { display: flex; align-items: center; gap: var(--ws-space-2); justify-content: center; }
  code { font-family: var(--font-mono); font-size: 0.92em; padding: 1px 4px; border-radius: var(--ws-radius-sm); background: var(--ws-color-sunken); }
</style>
