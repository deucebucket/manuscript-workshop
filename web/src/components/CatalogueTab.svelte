<script lang="ts">
  import { api, ApiError, type CatalogueRow } from '../lib/api';
  import { uploadFiles } from '../lib/upload';
  import type { JobStatusDto } from '../lib/importer';

  let { onStarted, initial = null }: { onStarted: (jobs: JobStatusDto[]) => void; initial?: File | null } = $props();

  let uploadId = $state<string | null>(null);
  let rows = $state<CatalogueRow[]>([]);
  let ticked = $state<Set<number>>(new Set());
  let busy = $state(false);
  let message = $state<string | null>(null);
  let picker: HTMLInputElement;

  // A catalogue dropped on the first tab arrives here already chosen.
  $effect(() => { if (initial) load(initial); });

  const usable = $derived(rows.filter((r) => r.manifest_url));

  async function load(file: File) {
    busy = true; message = null; rows = []; ticked = new Set();
    try {
      const up = await uploadFiles([{ file, path: file.name }], () => {});
      uploadId = up.upload_id;
      const r = await api.catalogueRows(up.upload_id);
      rows = r.rows;
      ticked = new Set(r.rows.filter((x) => x.manifest_url).map((x) => x.index));
      if (!r.rows.some((x) => x.manifest_url)) message = 'No column of IIIF manifest links was found in this file.';
    } catch (e) { message = e instanceof ApiError || e instanceof Error ? e.message : 'The catalogue could not be read.'; }
    finally { busy = false; }
  }

  function toggle(i: number, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(i); else next.delete(i);
    ticked = next;
  }

  async function start() {
    if (!uploadId || !ticked.size) return;
    busy = true; message = null;
    try {
      const { results } = await api.catalogueImport(uploadId, [...ticked].sort((a, b) => a - b));
      const jobs = results.flatMap((r) => ('job' in r ? [r.job] : []));
      const refused = results.length - jobs.length;
      if (refused) message = `${jobs.length} started; ${refused} could not be (a row without a link, or already in the library).`;
      if (jobs.length) onStarted(jobs);
    } catch (e) { message = e instanceof Error ? e.message : 'The import could not start.'; }
    finally { busy = false; }
  }
</script>

<div class="pick">
  <button type="button" disabled={busy} onclick={() => picker.click()}>Choose a CSV or TSV catalogue</button>
  <input bind:this={picker} type="file" hidden accept=".csv,.tsv,.tab"
         onchange={(e) => { const f = e.currentTarget.files?.[0]; if (f) load(f); e.currentTarget.value = ''; }} />
  <small>One row per manuscript, with a column of IIIF manifest links. Titles, dates and licences are read from their columns.</small>
</div>
{#if message}<p class="msg" role="status">{message}</p>{/if}
{#if rows.length}
  <div class="bar">
    <label><input type="checkbox" checked={ticked.size === usable.length && usable.length > 0}
                  onchange={(e) => (ticked = e.currentTarget.checked ? new Set(usable.map((r) => r.index)) : new Set())} /> All with a link</label>
    <span>{ticked.size} of {rows.length} selected</span>
  </div>
  <ul>
    {#each rows as r (r.index)}
      <li class:off={!r.manifest_url}>
        <label>
          <input type="checkbox" disabled={!r.manifest_url} checked={ticked.has(r.index)} onchange={(e) => toggle(r.index, e.currentTarget.checked)} />
          <span class="t">{r.title ?? r.id ?? r.manifest_url ?? `Row ${r.index + 1}`}</span>
          <small>{[r.institution, r.shelfmark, r.date, r.licence].filter(Boolean).join(' · ') || (r.manifest_url ? '' : 'no link in this row')}</small>
        </label>
      </li>
    {/each}
  </ul>
  <div class="actions"><button type="button" class="go" disabled={busy || !ticked.size} onclick={start}>Import selected ({ticked.size})</button></div>
{/if}

<style>
  .pick { display: grid; gap: 8px; justify-items: start; }
  small { color: var(--muted); }
  button { min-height: 48px; padding: 0 16px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  .go { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  button:disabled { opacity: 0.5; cursor: default; }
  .msg { margin: 0; padding: 8px 10px; border-radius: 10px; background: #3a2c0f; color: #f3d9a0; }
  .bar { display: flex; justify-content: space-between; align-items: center; gap: 8px; color: var(--muted); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; max-height: 40dvh; overflow-y: auto; }
  li label { display: grid; grid-template-columns: 28px 1fr; column-gap: 8px; align-items: center; min-height: 48px; padding: 4px 6px; border-radius: 8px; }
  li label:hover { background: var(--panel-2); }
  li.off { opacity: 0.55; }
  li small { grid-column: 2; overflow-wrap: anywhere; }
  .t { font-weight: 600; overflow-wrap: anywhere; }
  .actions { display: flex; justify-content: flex-end; }
  input[type='checkbox'] { width: 22px; height: 22px; }
  button:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
