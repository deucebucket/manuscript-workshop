<script lang="ts">
  import { api, type CountEntry, type CountInput, type CountItem, type CountRow, type FieldKind, type PageCounts } from '../lib/api';
  import { fieldId, fieldLabel, formatLegend, parseCount, parseGroup, parseLegend, parseSequence } from '../lib/counts';
  import AuthorBadge from './AuthorBadge.svelte';
  import { autogrow } from '../lib/autogrow';

  let { m, counts, counted, total, onClose, onSave, onNext, onFieldsChanged, error }: {
    m: string;
    counts: PageCounts;
    counted: number;
    total: number;
    onClose: () => void;
    onSave: (field: string, input: CountInput) => Promise<void>;
    onNext: () => void;
    onFieldsChanged: () => void;
    error: string | null;
  } = $props();

  // Text typed but not yet saved, per field; cleared once the server value arrives.
  let drafts = $state<Record<string, string>>({});
  let notes = $state<Record<string, string>>({});
  let itemDrafts = $state<Record<string, CountItem[]>>({});
  let saved = $state<Record<string, 'saving' | 'saved' | 'failed' | undefined>>({});
  let history = $state<CountRow[] | null>(null);
  let historyOpen = $state<Record<string, boolean>>({});
  let editing = $state<string | null>(null); // field whose definition is being edited
  let adding = $state(false);
  let form = $state({ name: '', group: '', kind: 'number' as FieldKind, legend: '', mergeInto: '' });
  let formError = $state<string | null>(null);
  const timers: Record<string, ReturnType<typeof setTimeout>> = {};
  // Bumped on every edit of a field's items, so a save that finishes late keeps newer typing.
  const itemVer: Record<string, number> = {};

  const label = (f: CountEntry) => f.name ?? fieldLabel(f.field);
  const kindOf = (f: CountEntry): FieldKind => f.kind ?? 'number';
  const shown = (f: string, v: number | null) => drafts[f] ?? (v === null ? '' : String(v));
  const groupKey = (f: CountEntry) => (f.group ?? []).join(' › ');
  const groups = $derived.by(() => {
    const out: [string, CountEntry[]][] = [];
    for (const f of counts.fields) {
      const g = groupKey(f);
      const slot = out.find(([k]) => k === g);
      if (slot) slot[1].push(f); else out.push([g, [f]]);
    }
    return out;
  });
  const items = (f: CountEntry): CountItem[] => itemDrafts[f.field] ?? (f.data && 'items' in f.data ? f.data.items : []);
  const sequence = (f: CountEntry) => (f.data && 'sequence' in f.data ? f.data.sequence.join(' ') : '');

  async function save(field: string, input: CountInput) {
    saved[field] = 'saving';
    const ver = itemVer[field] ?? 0;
    try {
      await onSave(field, input);
      saved[field] = 'saved';
      delete drafts[field];
      if ((itemVer[field] ?? 0) === ver) delete itemDrafts[field];
      if (history) loadHistory();
      clearTimeout(timers[field]);
      timers[field] = setTimeout(() => (saved[field] = undefined), 2000);
    } catch { saved[field] = 'failed'; }
  }
  function commitText(field: string, current: number | null) {
    const text = drafts[field];
    if (text === undefined) return;
    const v = parseCount(text);
    if (v === undefined) { delete drafts[field]; return; }
    if (v !== current) save(field, v); else delete drafts[field];
  }
  function step(field: string, current: number | null, d: number) {
    const base = drafts[field] !== undefined ? (parseCount(drafts[field]) ?? current ?? 0) : (current ?? 0);
    save(field, Math.max(0, Math.min(1_000_000, (base ?? 0) + d)));
  }
  const saveNote = (f: CountEntry) => {
    const n = notes[f.field];
    if (n === undefined || n.trim() === (f.note ?? '')) { delete notes[f.field]; return; }
    const input: CountInput = f.data && 'items' in f.data ? { items: f.data.items, note: n.trim() }
      : f.data && 'sequence' in f.data ? { sequence: f.data.sequence, note: n.trim() } : { value: f.value, note: n.trim() };
    save(f.field, input).then(() => delete notes[f.field]);
  };
  function setItem(f: CountEntry, i: number, patch: Partial<CountItem>) {
    const next = items(f).map((it, j) => (j === i ? { ...it, ...patch } : it));
    itemVer[f.field] = (itemVer[f.field] ?? 0) + 1;
    itemDrafts[f.field] = next;
  }
  function commitItems(f: CountEntry) {
    const list = (itemDrafts[f.field] ?? items(f)).filter((it) => Number.isFinite(it.value) && it.value >= 0)
      .map((it) => ({ value: Math.round(it.value), ...(it.label?.trim() ? { label: it.label.trim() } : {}) }));
    if (list.length === 0) { save(f.field, null); return; }
    save(f.field, { items: list });
  }
  function commitSequence(f: CountEntry, text: string) {
    const seq = parseSequence(text);
    if (seq.join(' ') === sequence(f)) return;
    save(f.field, seq.length ? { sequence: seq } : null);
  }

  async function loadHistory() {
    history = await api.countHistory(counts.manuscript, counts.page).catch(() => history);
  }
  const rowsFor = (field: string) => (history ?? []).filter((r) => r.field === field);
  const fmtRow = (r: CountRow) => {
    if (r.data && 'items' in r.data) return `${r.value} = ${r.data.items.map((i) => (i.label ? `${i.label} ${i.value}` : i.value)).join(' + ')}`;
    if (r.data && 'sequence' in r.data) return `${r.data.sequence.join(' ')} (${r.value})`;
    return r.value === null ? 'cleared' : String(r.value);
  };
  const when = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' });

  function openAdd() { adding = true; editing = null; formError = null; form = { name: '', group: '', kind: 'number', legend: '', mergeInto: '' }; }
  function openEdit(f: CountEntry) {
    editing = f.field; adding = false; formError = null;
    form = { name: label(f), group: (f.group ?? []).join(' › '), kind: kindOf(f), legend: formatLegend(f.legend ?? {}), mergeInto: '' };
  }
  async function submitField() {
    formError = null;
    const name = form.name.trim();
    if (!name) { formError = 'Give the field a name.'; return; }
    const id = editing ?? fieldId(name, counts.fields.map((f) => f.field));
    try {
      await api.putCountField(m, id, {
        name, group: parseGroup(form.group), kind: form.kind, legend: parseLegend(form.legend),
        merged_into: editing && form.mergeInto ? form.mergeInto : null,
      });
      adding = false; editing = null;
      onFieldsChanged();
    } catch (e) { formError = String(e instanceof Error ? e.message : e); }
  }
  const pct = $derived(total ? Math.round((counted / total) * 100) : 0);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="sheet" aria-label="Counts" onkeydown={(e) => { if (e.key === 'Escape') onClose(); }}>
  <header>
    <span class="handle" aria-hidden="true"></span>
    <h2>Counts</h2>
    <button type="button" class="small" onclick={() => (history ? (history = null) : loadHistory())}>{history ? 'Hide history' : 'History'}</button>
    <button type="button" class="close" aria-label="Close counts" onclick={onClose}>&times;</button>
  </header>

  <div class="scroll">
    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#each groups as [g, fields] (g)}
      {#if g}<h3 class="group">{g}</h3>{/if}
      {#each fields as f (f.field)}
        <div class="row">
          <div class="label">
            <button type="button" class="name" title="Rename, regroup or merge this field" onclick={() => (editing === f.field ? (editing = null) : openEdit(f))}>{label(f)} <span class="kind">{kindOf(f) === 'list' ? 'per item' : kindOf(f) === 'sequence' ? 'sequence' : ''}</span></button>
            <span class="state" role="status" aria-live="polite">
              {#if saved[f.field] === 'saving'}saving...{:else if saved[f.field] === 'saved'}<b class="ok">saved &#10003;</b>{:else if saved[f.field] === 'failed'}<b class="bad">not saved</b>{:else if f.value === null}<i>missing</i>{:else if kindOf(f) !== 'number'}<b>total {f.value}</b>{/if}
            </span>
          </div>

          {#if kindOf(f) === 'list'}
            <div class="items">
              {#each items(f) as it, i}
                <div class="item">
                  <input class="ilabel" placeholder={`item ${i + 1}`} aria-label={`Label of item ${i + 1}`} value={it.label ?? ''}
                         oninput={(e) => setItem(f, i, { label: e.currentTarget.value })} onblur={() => commitItems(f)} />
                  <input class="ivalue" inputmode="numeric" aria-label={`Count of item ${i + 1}`} value={String(it.value)}
                         oninput={(e) => setItem(f, i, { value: Number(e.currentTarget.value) })} onblur={() => commitItems(f)}
                         onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
                  <button type="button" aria-label={`Remove item ${i + 1}`} onclick={() => { itemVer[f.field] = (itemVer[f.field] ?? 0) + 1; itemDrafts[f.field] = items(f).filter((_, j) => j !== i); commitItems(f); }}>&times;</button>
                </div>
              {/each}
              <button type="button" class="add-item" onclick={() => { itemVer[f.field] = (itemVer[f.field] ?? 0) + 1; itemDrafts[f.field] = [...items(f), { label: '', value: 0 }]; }}>+ item</button>
            </div>
          {:else if kindOf(f) === 'sequence'}
            <input class="seq" placeholder="e.g. y g y g" aria-label={`${label(f)} sequence`} autocapitalize="none" autocomplete="off"
                   value={sequence(f)} onblur={(e) => commitSequence(f, e.currentTarget.value)}
                   onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
            {#if f.legend && Object.keys(f.legend).length}<p class="legend">{formatLegend(f.legend)}</p>{/if}
          {:else}
            <div class="stepper">
              <button type="button" aria-label={`Decrease ${label(f)}`} disabled={(f.value ?? 0) <= 0 && drafts[f.field] === undefined} onclick={() => step(f.field, f.value, -1)}>&minus;</button>
              <input id={`c-${f.field}`} inputmode="numeric" pattern="[0-9]*" autocomplete="off" placeholder="--" aria-label={label(f)}
                     value={shown(f.field, f.value)}
                     oninput={(e) => (drafts[f.field] = e.currentTarget.value)}
                     onblur={() => commitText(f.field, f.value)}
                     onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
              <button type="button" aria-label={`Increase ${label(f)}`} onclick={() => step(f.field, f.value, 1)}>+</button>
            </div>
          {/if}
          <textarea class="note" rows="1" placeholder="note (optional)" aria-label={`Note for ${label(f)}`} autocomplete="off" use:autogrow={160}
                 value={notes[f.field] ?? f.note ?? ''}
                 oninput={(e) => (notes[f.field] = e.currentTarget.value)}
                 onblur={() => saveNote(f)}
                 onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); e.currentTarget.blur(); } }}></textarea>
          {#if f.author}<p class="by"><AuthorBadge author={f.author} /> {when(f.ts_ms!)}{f.from ? ` · from merged field ${f.from}` : ''}</p>{/if}
          {#if history && rowsFor(f.field).length > 1}
            <button type="button" class="hist-toggle" aria-expanded={!!historyOpen[f.field]} onclick={() => (historyOpen[f.field] = !historyOpen[f.field])}>{rowsFor(f.field).length} entries</button>
            {#if historyOpen[f.field]}
              <ol class="hist">{#each rowsFor(f.field) as r}<li>{fmtRow(r)}{r.note ? ` — ${r.note}` : ''} <span class="muted">{r.author} · {when(r.ts_ms)}</span></li>{/each}</ol>
            {/if}
          {/if}

          {#if editing === f.field}
            {@render fieldForm(f.builtin ?? false)}
          {/if}
        </div>
      {/each}
    {/each}

    {#if adding}
      <div class="row">{@render fieldForm(false)}</div>
    {:else}
      <button type="button" class="add-field" onclick={openAdd}>+ New count field</button>
    {/if}

    <div class="progress">
      <p><b>{counted}/{total}</b> pages have every configured field counted</p>
      <div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax={total} aria-valuenow={counted} aria-label="Pages counted"><span style:width={`${pct}%`}></span></div>
      <button type="button" class="primary" disabled={counted >= total} onclick={onNext}>Next uncounted page &rsaquo;</button>
    </div>
  </div>
</section>

{#snippet fieldForm(builtin: boolean)}
  <form class="fieldform" onsubmit={(e) => { e.preventDefault(); submitField(); }}>
    <h4>{editing ? 'Edit field' : 'New count field'} <small>(shared by every page)</small></h4>
    <label>Name<input bind:value={form.name} placeholder="e.g. root stems" /></label>
    <label>Group <small>(optional, e.g. Roots or Plant › Roots)</small><input bind:value={form.group} /></label>
    <label>Kind
      <select bind:value={form.kind}>
        <option value="number">One number</option>
        <option value="list">A number per item (vine, flower, ring…)</option>
        <option value="sequence">A sequence of labels (e.g. y g y g)</option>
      </select>
    </label>
    {#if form.kind === 'sequence'}<label>Legend <small>(e.g. y=yellow, g=green)</small><input bind:value={form.legend} /></label>{/if}
    {#if editing && !builtin}
      <label>Merge into <small>(hides this field; its values show under the other where it has none)</small>
        <select bind:value={form.mergeInto}>
          <option value="">Do not merge</option>
          {#each counts.fields.filter((x) => x.field !== editing) as x}<option value={x.field}>{label(x)}</option>{/each}
        </select>
      </label>
    {/if}
    {#if formError}<p class="error">{formError}</p>{/if}
    <div class="btns">
      <button type="submit" class="primary">{editing ? 'Save field' : 'Add field'}</button>
      <button type="button" class="small" onclick={() => { adding = false; editing = null; }}>Cancel</button>
    </div>
  </form>
{/snippet}

<style>
  .sheet { display: flex; flex-direction: column; background: var(--panel); color: var(--text); min-height: 0; height: 100%; }
  header { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 16px; border-bottom: 1px solid var(--line); position: relative; }
  .handle { position: absolute; top: 6px; left: 50%; width: 40px; height: 4px; border-radius: 2px; background: var(--line); margin-left: -20px; }
  h2 { margin: 8px 0 0; font-size: 1rem; flex: 1; }
  h3.group { margin: 14px 0 0; font-size: 0.85rem; text-transform: uppercase; letter-spacing: 0.05em; color: var(--accent); }
  h4 { margin: 0; font-size: 0.95rem; }
  .close { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .small { min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; }
  .scroll { overflow-y: auto; padding: 8px 16px 24px; flex: 1; overscroll-behavior: contain; }
  .row { padding: 12px 0; border-bottom: 1px solid var(--line); display: grid; gap: 8px; }
  .label { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; }
  .name { background: none; border: 0; padding: 0; color: var(--text); font: 600 1rem system-ui, sans-serif; text-align: left; cursor: pointer; text-transform: capitalize; min-height: 32px; }
  .kind { font-size: 0.7rem; text-transform: uppercase; color: var(--muted); font-weight: 400; }
  .state { font-size: 0.8rem; color: var(--muted); }
  .ok { color: #5fd38d; } .bad { color: #ffb4a8; }
  .stepper { display: grid; grid-template-columns: 64px 1fr 64px; gap: 8px; }
  .stepper button { height: 64px; font-size: 2rem; border-radius: 14px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; touch-action: manipulation; }
  .stepper button:active { background: var(--accent); color: var(--on-accent); }
  .stepper input { height: 64px; text-align: center; font-size: 1.8rem; font-weight: 700; }
  .items { display: grid; gap: 6px; }
  .item { display: grid; grid-template-columns: 1fr 80px 44px; gap: 6px; }
  .item button, .add-item, .hist-toggle { min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; }
  .ivalue { text-align: center; font-weight: 700; font-size: 1.2rem; }
  .seq { font-family: ui-monospace, monospace; letter-spacing: 0.1em; }
  .legend { margin: 0; font-size: 0.8rem; color: var(--muted); }
  textarea.note { resize: none; overflow-wrap: anywhere; font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 10px 12px; min-height: 44px; width: 100%; box-sizing: border-box; }
  input, select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 10px 12px; min-height: 44px; width: 100%; box-sizing: border-box; }
  .note { font-size: 0.9rem; }
  .by { margin: 0; font-size: 0.75rem; color: var(--muted); display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .hist-toggle { justify-self: start; min-height: 36px; padding: 0 10px; font-size: 0.8rem; }
  .hist { margin: 0; padding-left: 20px; font-size: 0.82rem; display: grid; gap: 2px; }
  .muted { color: var(--muted); }
  .add-field { margin-top: 14px; width: 100%; min-height: 52px; border-radius: 12px; border: 2px dashed var(--line); background: none; color: var(--text); font-weight: 600; cursor: pointer; }
  .fieldform { display: grid; gap: 8px; background: var(--bg); border: 1px solid var(--line); border-radius: 12px; padding: 10px; }
  .fieldform label { display: grid; gap: 4px; font-size: 0.85rem; }
  .btns { display: flex; gap: 8px; }
  .progress { margin-top: 18px; display: grid; gap: 8px; }
  .progress p { margin: 0; }
  .bar { height: 8px; border-radius: 4px; background: var(--bg); border: 1px solid var(--line); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); }
  button.primary { min-height: 52px; border-radius: 12px; border: 0; background: var(--accent); color: var(--on-accent); font: 700 1rem system-ui, sans-serif; cursor: pointer; padding: 0 16px; }
  button:disabled { opacity: 0.4; cursor: default; }
  button:focus-visible, input:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .error { background: #4a1d17; color: #ffd6cf; padding: 10px 12px; border-radius: 10px; }
</style>
