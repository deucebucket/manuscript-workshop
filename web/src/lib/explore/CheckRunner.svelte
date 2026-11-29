<script lang="ts">
  /**
   * Check the reading: a queue of items. Each shows a crop of the page and the competing readings of it
   * (the machine's, and the transcriptions'); the reader taps the one that matches the ink. One tap saves
   * the answer as a note and moves on. Nothing here says which reading is right.
   */
  import { untrack } from 'svelte';
  import { api, ApiError } from '../api';
  import CropView from './CropView.svelte';
  import { saveAnnotation } from './api';
  import { answerNote, answers, optionsFor, orderedReadings } from './check';
  import { KIND_ICON, KIND_LABEL } from './explain';
  import { runId, type NoteRow } from './progress';
  import type { Task } from './types';

  let { m, task, myNotes, onSaved, onNext, onBack }: {
    m: string; task: Task; myNotes: NoteRow[]; onSaved: () => void; onNext: (() => void) | null; onBack: () => void;
  } = $props();

  const t = $derived(task.data);
  const items = $derived(t.check?.items ?? []);
  const done = $derived(answers(myNotes, task.key));
  /** Answers given in this visit, before the notes list is refreshed. */
  let local = $state<Record<string, string>>({});
  const mine = (id: string) => local[id] ?? done.get(id) ?? null;
  const answered = $derived(items.filter((i) => mine(i.id) !== null).length);

  let at = $state(0);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let queued = $state(false);
  const shas = new Map<string, string>();
  const run = runId();

  $effect(() => {
    task.key;
    local = {}; error = null; queued = false;
    // Start at the first unanswered item; refreshed notes must not move the reader afterwards.
    untrack(() => { const first = items.findIndex((i) => done.get(i.id) === undefined); at = first < 0 ? 0 : first; });
  });

  const item = $derived(items[at] ?? null);
  const options = $derived(item ? optionsFor(t.check?.options, item) : []);
  const readings = $derived(item ? orderedReadings(item) : []);
  const allDone = $derived(items.length > 0 && answered === items.length);

  async function choose(choice: string) {
    if (!item || saving) return;
    saving = true; error = null;
    const it = item;
    try {
      const page = it.region.page;
      if (!shas.has(page)) shas.set(page, (await api.page(m, page)).image.sha256);
      const n = answerNote(task, it, choice, run);
      const r = it.region;
      const saved = await saveAnnotation(m, page, { kind: 'note', body: n.body, tags: n.tags, fields: n.fields,
        region: { image: shas.get(page)!, shape: { type: 'rect', x: r.x, y: r.y, w: r.w, h: r.h } } });
      if (saved === null) queued = true;
      local = { ...local, [it.id]: choice };
      onSaved();
      const nextIdx = [...items.keys()].find((k) => k > at && mine(items[k].id) === null) ?? items.findIndex((i) => mine(i.id) === null);
      if (nextIdx >= 0) at = nextIdx;
    } catch (e) {
      error = e instanceof ApiError ? e.message : 'Could not save. Check the connection and try again.';
    } finally { saving = false; }
  }
</script>

<article class="runner">
  <button type="button" class="back" onclick={onBack}>‹ All investigations</button>
  <header>
    <span class="kind"><span aria-hidden="true">{KIND_ICON.check}</span> {KIND_LABEL.check}</span>
    <span class="page">{answered} of {items.length} answered</span>
  </header>
  <h2>{t.title}</h2>
  <p class="why"><span class="why-label">What we're trying to learn:</span> {t.why}</p>
  <progress max={items.length} value={answered} aria-label="Answered"></progress>

  {#if item}
    <p class="prompt">{t.check?.question ?? t.prompt ?? 'Which reading matches the ink?'}</p>
    <p class="where">Item {at + 1} of {items.length} · page {item.region.page}{item.line ? ` · line ${item.line}` : ''}{mine(item.id) ? ` · you answered: ${mine(item.id)}` : ''}</p>
    <div class="visual">
      <CropView {m} crop={item.region} line={item.line ?? null} label="Crop of the page: the unit in question" zoomable maxHeight="38dvh" />
    </div>
    <ul class="readings" aria-label="The readings of this unit">
      {#each readings as r}<li><span class="lab">{r.label}</span><span class="txt">{r.text === '' ? '(nothing)' : r.text}</span></li>{/each}
    </ul>
    {#if item.context?.length}
      <dl class="ctx">{#each item.context as c}<dt>{c.label}</dt><dd>{c.text}</dd>{/each}</dl>
    {/if}
    {#if item.note}<p class="hint">{item.note}</p>{/if}
    <div class="options" role="group" aria-label="Which matches the ink">
      {#each options as o}<button type="button" class:on={mine(item.id) === o} disabled={saving} onclick={() => choose(o)}>{o}</button>{/each}
    </div>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if queued}<p class="queued" role="status">You're offline: answers are kept on this device and will be saved when the connection is back.</p>{/if}
    <div class="row">
      <button type="button" class="ghost" disabled={at === 0} onclick={() => (at = Math.max(0, at - 1))}>‹ Previous</button>
      <button type="button" class="ghost" disabled={at >= items.length - 1} onclick={() => (at = Math.min(items.length - 1, at + 1))}>Skip ›</button>
    </div>
    <p class="fine">Each tap is saved as your note on page {item.region.page}, tagged <code>check-reading</code>. These are candidates from a machine reading, not certified errors.</p>
  {/if}
  {#if allDone}
    <p class="all" role="status">All {items.length} answered. Thank you.</p>
    {#if onNext}<button type="button" class="primary" onclick={onNext}>Next investigation ›</button>{/if}
  {/if}
</article>

<style>
  .runner { display: grid; gap: 12px; max-width: 760px; margin: 0 auto; }
  .back { justify-self: start; min-height: 44px; padding: 0 4px; border: 0; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  header { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .kind { font-size: 0.8rem; font-weight: 700; padding: 4px 10px; border-radius: 999px; background: var(--panel-2); border: 1px solid var(--line); }
  .page, .where, .hint, .fine { color: var(--muted); font-size: 0.85rem; margin: 0; }
  h2 { margin: 0; font-size: 1.3rem; line-height: 1.25; }
  .why { margin: 0; line-height: 1.5; padding: 10px 12px; border-left: 3px solid var(--accent); background: var(--panel); border-radius: 0 10px 10px 0; }
  .why-label { color: var(--muted); }
  progress { width: 100%; height: 8px; accent-color: var(--accent); }
  .prompt { margin: 0; font-weight: 700; font-size: 1.05rem; }
  .readings { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; }
  .readings li { display: grid; gap: 2px; justify-items: center; padding: 8px; border-radius: 12px; background: var(--panel); border: 1px solid var(--line); }
  .lab { color: var(--muted); font-size: 0.8rem; font-weight: 600; }
  .txt { font: 700 1.6rem ui-monospace, Menlo, monospace; overflow-wrap: anywhere; }
  .ctx { margin: 0; display: grid; grid-template-columns: auto 1fr; gap: 2px 10px; font-size: 0.82rem; }
  .ctx dt { color: var(--muted); }
  .ctx dd { margin: 0; font-family: ui-monospace, Menlo, monospace; overflow-wrap: anywhere; }
  .options { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; }
  .options button { min-height: 56px; border-radius: 14px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 700; cursor: pointer; }
  .options button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .row { display: flex; gap: 8px; }
  .row .ghost, .primary { min-height: 48px; padding: 0 18px; border-radius: 12px; font: inherit; font-weight: 600; cursor: pointer; background: var(--panel-2); color: var(--text); border: 1px solid var(--line); }
  .primary { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  button:disabled { opacity: 0.4; cursor: default; }
  .err { margin: 0; color: #ffb4a8; }
  .queued, .all { margin: 0; padding: 10px 12px; border-radius: 10px; background: var(--panel-2); border: 1px solid var(--accent); }
  code { font-size: 0.8rem; }
  button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
