<script lang="ts">
  import { api, ApiError } from '../lib/api';
  import { referencesLine, type RemovePreviewDto } from '../lib/importer';
  import ModalFrame from './ModalFrame.svelte';

  let { m, onClose, onRemoved }: { m: string; onClose: () => void; onRemoved: (slug: string) => void } = $props();

  let preview = $state<RemovePreviewDto | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  const msg = (e: unknown) => (e instanceof ApiError || e instanceof Error ? e.message : 'Something went wrong.');

  $effect(() => {
    preview = null; error = null;
    api.removePreview(m).then((p) => (preview = p), (e) => (error = msg(e)));
  });

  async function remove() {
    if (!preview) return;
    busy = true; error = null;
    try { await api.removeManuscript(preview.slug, preview.confirm); onRemoved(preview.slug); }
    catch (e) { error = msg(e); busy = false; }
  }
</script>

<ModalFrame title="Remove this manuscript?" {onClose}>
  {#if preview}
    <p><strong>{preview.title}</strong> ({preview.slug}), {preview.pages} page{preview.pages === 1 ? '' : 's'}.</p>
    <p>This will remove:</p>
    <ul>{#each preview.will_remove as w}<li>{w}</li>{/each}</ul>
    <p class="keep" data-test="references">{referencesLine(preview.references_left)}</p>
    {#if preview.importing}<p class="err" role="alert">An import into it is still running. Cancel it first.</p>{/if}
    <div class="actions">
      <button type="button" onclick={onClose}>Keep it</button>
      <button type="button" class="danger" disabled={busy || preview.importing} onclick={remove}>Remove it</button>
    </div>
  {:else if !error}
    <p>Checking what would be removed...</p>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</ModalFrame>

<style>
  p { margin: 0; }
  ul { margin: 0; padding-left: 20px; }
  .keep { padding: 8px 10px; border-radius: 10px; background: var(--bg); border: 1px solid var(--line); }
  .err { padding: 8px 10px; border-radius: 10px; background: #4a1d12; color: #ffd2c2; font-weight: 600; }
  .actions { display: flex; gap: 8px; justify-content: flex-end; }
  button { min-height: 48px; padding: 0 18px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  .danger { background: #a5472d; border-color: #a5472d; color: #fff; font-weight: 700; }
  button:disabled { opacity: 0.5; cursor: default; }
  button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
