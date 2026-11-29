<script lang="ts">
  import { api, ApiError } from '../lib/api';
  import { canImportText, humanSize, suggestLayer, textSummary, validLayerName, type TextPreviewDto } from '../lib/importer';
  import ModalFrame from './ModalFrame.svelte';

  let { m, title, onClose, onDone }: { m: string; title: string; onClose: () => void; onDone: () => void } = $props();

  /** The largest transcription the server reads. */
  const MAX_BYTES = 32 * 1024 * 1024;
  const FORMATS = ['', 'plain', 'tei', 'page-xml', 'alto', 'ivtff', 'csv', 'tsv', 'hocr'];

  let file = $state<File | null>(null);
  let format = $state('');
  let preview = $state<TextPreviewDto | null>(null);
  let layer = $state('');
  let busy = $state(false);
  let over = $state(false);
  let error = $state<string | null>(null);
  let result = $state<{ written: number; unchanged: number } | null>(null);
  let picker = $state<HTMLInputElement>();

  const msg = (e: unknown) => (e instanceof ApiError || e instanceof Error ? e.message : 'Something went wrong.');

  async function read(f: File | null | undefined, fmt = format) {
    if (!f) return;
    error = null; result = null; preview = null;
    if (f.size > MAX_BYTES) { error = `That file is ${humanSize(f.size)}; the limit is ${humanSize(MAX_BYTES)}.`; return; }
    file = f;
    if (!layer) layer = suggestLayer(f.name);
    busy = true;
    try { preview = await api.textsPreview(m, f, f.name, fmt || undefined); }
    catch (e) { error = msg(e); }
    finally { busy = false; }
  }

  async function add() {
    if (!preview) return;
    busy = true; error = null;
    try { result = await api.textsImport(m, preview.text_id, layer.trim()); preview = null; onDone(); }
    catch (e) { error = msg(e); }
    finally { busy = false; }
  }
</script>

<ModalFrame title={`Add a transcription to ${title}`} {onClose} wide>
  {#if result}
    <p role="status">Added as layer <strong>{layer}</strong>: {result.written} page{result.written === 1 ? '' : 's'} written{result.unchanged ? `, ${result.unchanged} already the same` : ''}.</p>
    <div class="actions"><button type="button" class="go" onclick={onClose}>Done</button></div>
  {:else}
    <div class="zone" class:over role="group" aria-label="Drop a transcription file"
         ondragover={(e) => { e.preventDefault(); over = true; }} ondragleave={() => (over = false)}
         ondrop={(e) => { e.preventDefault(); over = false; read(e.dataTransfer?.files?.[0]); }}>
      <p>{file ? file.name : 'Drop a transcription file here'}</p>
      <button type="button" disabled={busy} onclick={() => picker?.click()}>Choose a file</button>
      <input bind:this={picker} type="file" hidden onchange={(e) => { read(e.currentTarget.files?.[0]); e.currentTarget.value = ''; }} />
      <small>Plain text, TEI, PAGE-XML, ALTO, IVTFF, hOCR, or a CSV/TSV of page, line, text.</small>
    </div>
    {#if file}
      <label class="fmt">Format
        <select bind:value={format} onchange={() => read(file, format)} disabled={busy}>
          {#each FORMATS as f}<option value={f}>{f || 'Detect from the content'}</option>{/each}
        </select>
      </label>
    {/if}
    {#if preview}
      <p class="sum" data-test="text-summary">{textSummary(preview)}</p>
      {#each preview.warnings as w}<p class="warn">{w}</p>{/each}
      <ul class="pages" aria-label="Pages found">
        {#each preview.sample.slice(0, 8) as p}
          <li>
            <strong>{p.id ?? `page ${p.index + 1}`}</strong>
            <span class:miss={!p.matched_to}>{p.matched_to ? `goes to ${p.matched_to}` : 'matches no page'}</span>
            <small>{p.lines} line{p.lines === 1 ? '' : 's'}{p.boxes ? `, ${p.boxes} with a box` : ''}</small>
            <pre>{p.sample.join('\n')}</pre>
          </li>
        {/each}
        {#if preview.sample.length > 8}<li class="more">and {preview.sample.length - 8} more pages</li>{/if}
      </ul>
      <label class="layer">Layer name
        <input bind:value={layer} aria-invalid={!validLayerName(layer.trim())} aria-describedby="layer-help" />
        <small id="layer-help">Letters, digits and . _ : - only. Adding the same text again changes nothing.</small>
      </label>
      <div class="actions">
        <button type="button" onclick={onClose}>Cancel</button>
        <button type="button" class="go" disabled={busy || !canImportText(preview, layer.trim())} onclick={add}>Add transcription</button>
      </div>
    {/if}
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</ModalFrame>

<style>
  .zone { display: grid; gap: 8px; justify-items: center; text-align: center; padding: 18px 12px; border: 2px dashed var(--line); border-radius: 14px; background: var(--bg); }
  .zone.over { border-color: var(--accent); background: var(--panel-2); }
  .zone p { margin: 0; font-weight: 700; overflow-wrap: anywhere; }
  small { color: var(--muted); }
  label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  input, select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; min-height: 48px; padding: 0 10px; box-sizing: border-box; width: 100%; }
  .sum { margin: 0; font-weight: 700; }
  .pages { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; max-height: 32dvh; overflow-y: auto; }
  .pages li { display: grid; grid-template-columns: auto 1fr auto; gap: 2px 10px; padding: 6px 8px; border: 1px solid var(--line); border-radius: 8px; }
  .pages pre { grid-column: 1 / -1; margin: 0; font-size: 0.8rem; color: var(--muted); white-space: pre-wrap; overflow-wrap: anywhere; }
  .miss { color: #f3d9a0; }
  .more { color: var(--muted); }
  .warn { margin: 0; padding: 6px 10px; border-radius: 8px; background: #3a2c0f; color: #f3d9a0; font-size: 0.9rem; }
  .err { margin: 0; padding: 8px 10px; border-radius: 10px; background: #4a1d12; color: #ffd2c2; font-weight: 600; }
  .actions { display: flex; gap: 8px; justify-content: flex-end; }
  button { min-height: 48px; padding: 0 18px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  .go { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  button:disabled { opacity: 0.5; cursor: default; }
  button:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
