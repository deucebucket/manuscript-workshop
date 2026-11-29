<script lang="ts">
  import { classifyFiles, classifyLink, humanSize, looksLikePath, type DropClass } from '../lib/importer';
  import { collectDropped, fromInput, type UploadItem } from '../lib/upload';

  let { busy = false, onFiles, onLink }: {
    busy?: boolean; onFiles: (items: UploadItem[], what: DropClass) => void; onLink: (url: string) => void;
  } = $props();

  let over = $state(false);
  let link = $state('');
  let problem = $state<string | null>(null);
  let picker: HTMLInputElement;
  let folderPicker: HTMLInputElement;

  function offer(items: UploadItem[]) {
    problem = null;
    const what = classifyFiles(items.map((i) => ({ name: i.path, size: i.file.size })));
    if (what.kind === 'none' || what.kind === 'refused') { problem = what.message; return; }
    onFiles(items, what);
  }

  async function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    if (busy || !e.dataTransfer) return;
    try { offer(await collectDropped(e.dataTransfer)); } catch { problem = 'Could not read what was dropped. Try the buttons instead.'; }
  }

  function picked(e: Event & { currentTarget: HTMLInputElement }) {
    const files = e.currentTarget.files;
    if (files?.length) offer(fromInput(files));
    e.currentTarget.value = '';
  }

  function go(e: SubmitEvent) {
    e.preventDefault();
    problem = null;
    if (looksLikePath(link)) { problem = 'A browser cannot read a path on the server. Drop the folder here, or paste a link.'; return; }
    const c = classifyLink(link);
    if (!c.ok) { problem = c.message; return; }
    onLink(c.url);
  }
</script>

<div class="zone" class:over class:busy role="group" aria-label="Add by dropping files"
     ondragover={(e) => { e.preventDefault(); over = true; }} ondragleave={() => (over = false)} ondrop={drop}>
  <p class="big">Drop a folder, zip, PDF or page images here</p>
  <div class="picks">
    <button type="button" disabled={busy} onclick={() => picker.click()}>Choose files</button>
    <button type="button" disabled={busy} onclick={() => folderPicker.click()}>Choose a folder</button>
  </div>
  <input bind:this={picker} type="file" multiple hidden accept=".zip,.pdf,.jpg,.jpeg,.png,.tif,.tiff,.csv,.tsv" onchange={picked} />
  <input bind:this={folderPicker} type="file" hidden {...{ webkitdirectory: true }} onchange={picked} />
  <small>Up to {humanSize(2 * 1024 ** 3)} by default. A catalogue (csv or tsv) lists many manuscripts.</small>
</div>

<form class="link" onsubmit={go}>
  <label>Or paste a link
    <input type="url" placeholder="https://example.org/iiif/manifest.json" bind:value={link} disabled={busy}
           autocomplete="off" spellcheck="false" aria-describedby="link-help" />
  </label>
  <button type="submit" disabled={busy || !link.trim()}>Look</button>
  <small id="link-help">A IIIF manifest or collection, or a catalogue or viewer page that has one.</small>
</form>
{#if problem}<p class="problem" role="alert">{problem}</p>{/if}

<style>
  .zone { display: grid; gap: 10px; justify-items: center; text-align: center; padding: 22px 14px; border: 2px dashed var(--line); border-radius: 14px; background: var(--bg); }
  .zone.over { border-color: var(--accent); background: var(--panel-2); }
  .zone.busy { opacity: 0.6; }
  .big { margin: 0; font-weight: 700; }
  .picks { display: flex; gap: 8px; flex-wrap: wrap; justify-content: center; }
  small { color: var(--muted); }
  button { min-height: 48px; padding: 0 16px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  button:hover:not(:disabled) { border-color: var(--accent); }
  button:disabled { opacity: 0.5; cursor: default; }
  .link { display: grid; grid-template-columns: 1fr auto; gap: 6px 8px; align-items: end; }
  .link label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  .link small { grid-column: 1 / -1; }
  input[type='url'] { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; min-height: 48px; padding: 0 10px; width: 100%; box-sizing: border-box; }
  .problem { margin: 0; padding: 8px 10px; border-radius: 10px; background: #4a1d12; color: #ffd2c2; font-weight: 600; }
  button:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
