<script lang="ts">
  import { api, ApiError, type DiscoverHit } from '../lib/api';
  import type { DropClass, JobStatusDto, PlanViewDto } from '../lib/importer';
  import { uploadFiles, type UploadItem } from '../lib/upload';
  import { humanSize } from '../lib/importer';
  import CatalogueTab from './CatalogueTab.svelte';
  import DropZone from './DropZone.svelte';
  import ImportForm from './ImportForm.svelte';
  import ModalFrame from './ModalFrame.svelte';
  import SearchTab from './SearchTab.svelte';

  let { onClose, onStarted, onOpenExisting }: {
    onClose: () => void;
    onStarted: (jobs: JobStatusDto[]) => void;
    onOpenExisting: (slug: string) => void;
  } = $props();

  type Tab = 'add' | 'search' | 'catalogue';
  let tab = $state<Tab>('add');
  let busy = $state(false);
  let status = $state<string | null>(null);
  let sent = $state<{ sent: number; total: number } | null>(null);
  let error = $state<string | null>(null);
  let planned = $state<{ id: string; plan: PlanViewDto } | null>(null);
  let catalogueFile = $state<File | null>(null);

  const msg = (e: unknown) => (e instanceof ApiError || e instanceof Error ? e.message : 'Something went wrong.');

  async function preview(input: string, what: string) {
    busy = true; error = null; status = what;
    try {
      const r = await api.importPreview(input);
      planned = { id: r.plan_id, plan: r.plan };
    } catch (e) { error = msg(e); }
    finally { busy = false; status = null; sent = null; }
  }

  async function files(items: UploadItem[], what: DropClass) {
    if (what.kind === 'catalogue') { catalogueFile = items[0].file; tab = 'catalogue'; return; }
    busy = true; error = null; status = 'Uploading';
    try {
      const up = await uploadFiles(items, (s, total) => (sent = { sent: s, total }));
      sent = null;
      await preview(`upload:${up.upload_id}`, 'Reading');
    } catch (e) { error = msg(e); busy = false; status = null; sent = null; }
  }

  async function start(edits: Record<string, string | boolean>) {
    if (!planned) return;
    busy = true; error = null;
    try {
      const { job } = await api.importStart(planned.id, edits);
      onStarted([job]);
    } catch (e) { error = msg(e); }
    finally { busy = false; }
  }

  const fromHit = (h: DiscoverHit) => preview(h.manifest_url, 'Reading');
  const tabs: [Tab, string][] = [['add', 'Add'], ['search', 'Search'], ['catalogue', 'Catalogue']];
</script>

<ModalFrame title="Add a manuscript" {onClose} wide>
  {#if planned}
    {#key planned.id}
      <ImportForm plan={planned.plan} {busy} onStart={start} {onOpenExisting}
                  onPickEntry={(u) => preview(u, 'Reading')} onBack={() => { planned = null; error = null; }} />
    {/key}
  {:else}
    <div class="tabs" role="tablist" aria-label="Ways to add">
      {#each tabs as [id, label]}
        <button type="button" role="tab" id={`add-tab-${id}`} aria-selected={tab === id} aria-controls="add-panel"
                class:on={tab === id} onclick={() => (tab = id)}>{label}</button>
      {/each}
    </div>
    <div id="add-panel" role="tabpanel" aria-labelledby={`add-tab-${tab}`} class="panel">
      {#if tab === 'add'}
        <DropZone {busy} onFiles={files} onLink={(u) => preview(u, 'Reading')} />
      {:else if tab === 'search'}
        <SearchTab {busy} onPick={fromHit} />
      {:else}
        <CatalogueTab initial={catalogueFile} onStarted={onStarted} />
      {/if}
    </div>
  {/if}
  {#if status}
    <div class="status" role="status">
      {status}...
      {#if sent}<progress max={sent.total} value={sent.sent}></progress> {humanSize(sent.sent)} of {humanSize(sent.total)}{/if}
    </div>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</ModalFrame>

<style>
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid var(--line); }
  .tabs button { min-height: 48px; padding: 0 16px; background: none; border: 0; border-bottom: 3px solid transparent; color: var(--muted); font: inherit; font-weight: 600; cursor: pointer; }
  .tabs button.on { color: var(--text); border-bottom-color: var(--accent); }
  .panel { display: grid; gap: 12px; }
  .status { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; color: var(--muted); }
  progress { width: 180px; accent-color: var(--accent); }
  .err { margin: 0; padding: 8px 10px; border-radius: 10px; background: #4a1d12; color: #ffd2c2; font-weight: 600; }
  button:focus-visible { outline: 3px solid var(--focus); outline-offset: -2px; }
</style>
