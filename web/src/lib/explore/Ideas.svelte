<script lang="ts">
  /** Idea notebook: jot, check what's known, turn into a test stub for the coordinator. */
  import { api, ApiError, type Page, type RecordView } from '../api';
  import type { Composition } from '../lab';
  import CropView from './CropView.svelte';
  import { kbSearch, xapi, type KbHit } from './api';
  import { draftPrereg, ideaFileName, ideaMarkdown, ideaTitle } from './prereg';
  import { ago, isUrl } from './explain';
  import type { Crop, Idea, IdeaData, Prereg } from './types';
  import type { Pt } from './reveal';

  let { m, me, ideas, open, onOpen, onChanged }: {
    m: string; me: string; ideas: Idea[]; open: string | null; onOpen: (key: string | null) => void; onChanged: () => void;
  } = $props();

  const mine = $derived(ideas.filter((i) => i.author === me).sort((a, b) => b.ts_ms - a.ts_ms));
  const current = $derived(open ? ideas.find((i) => i.key === open) ?? null : null);

  // ---------------------------------------------------------------- new idea
  let text = $state('');
  let crop = $state<Crop | null>(null);
  let composition = $state<string | null>(null);
  let pages = $state<Page[]>([]);
  let comps = $state<RecordView<Composition>[]>([]);
  let attach = $state<'none' | 'crop' | 'lab'>('none');
  let pickPage = $state('');
  let corners = $state<Pt[]>([]);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    api.pages(m).then((p) => { pages = p; if (!pickPage && p[0]) pickPage = p.find((x) => /^f\d/.test(x.page))?.page ?? p[0].page; }, () => {});
    api.compositions(m).then((cs) => (comps = cs.filter((c) => c.author === me).sort((a, b) => b.ts_ms - a.ts_ms)), () => {});
  });

  function corner(p: Pt) {
    const pts = corners.length >= 2 ? [p] : [...corners, p];
    corners = pts;
    if (pts.length === 2) {
      const [a, b] = pts;
      const x = Math.min(a.x, b.x), y = Math.min(a.y, b.y), w = Math.abs(a.x - b.x), h = Math.abs(a.y - b.y);
      crop = w > 0.005 && h > 0.005 ? { page: pickPage, x, y, w, h } : null;
    } else crop = null;
  }

  async function put(key: string, d: IdeaData) {
    busy = true; error = null;
    try { await xapi.putIdea(m, key, d); onChanged(); return true; }
    catch (e) { error = e instanceof ApiError ? e.message : 'Could not save (offline?). Your text is still here.'; return false; }
    finally { busy = false; }
  }

  async function create() {
    if (!text.trim()) return;
    const key = `idea-${Date.now().toString(36)}`;
    const ok = await put(key, { text: text.trim(), title: ideaTitle(text), crop: attach === 'crop' ? crop : null, composition: attach === 'lab' ? composition : null, status: 'note' });
    if (ok) { text = ''; crop = null; corners = []; attach = 'none'; composition = null; onOpen(key); }
  }

  // ---------------------------------------------------------------- one idea
  let hits = $state<KbHit[] | null>(null);
  let via = $state<string>('');
  let checking = $state(false);
  let draft = $state<Prereg | null>(null);

  $effect(() => {
    const c = current;
    hits = c?.data.checked ? (c.data.checked.hits as KbHit[]) : null;
    draft = c?.data.prereg ? { ...c.data.prereg } : null;
  });

  async function check() {
    if (!current) return;
    checking = true;
    try {
      const r = await kbSearch(m, current.data.text);
      hits = r.hits; via = r.via;
      await put(current.key, { ...current.data, status: current.data.status === 'note' || !current.data.status ? 'checked' : current.data.status,
        checked: { ts_ms: Date.now(), hits: r.hits.map((h) => ({ key: h.key, title: h.title, status: h.status, source: h.source, snippet: h.snippet, round: h.round })) } });
    } catch { error = 'The lookup failed. Try again when online.'; }
    finally { checking = false; }
  }

  function makeTest() { if (current) draft = draftPrereg(current.data.text, current.data.crop?.page ?? null); }
  async function saveTest(queue: boolean) {
    if (!current || !draft) return;
    await put(current.key, { ...current.data, prereg: draft, status: queue ? 'queued' : 'test-drafted' });
  }

  function download() {
    if (!current) return;
    const blob = new Blob([ideaMarkdown(current, m)], { type: 'text/markdown' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob); a.download = ideaFileName(current); a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  let copied = $state(false);
  async function copy() {
    if (!current) return;
    try { await navigator.clipboard.writeText(ideaMarkdown(current, m)); copied = true; setTimeout(() => (copied = false), 1500); } catch { download(); }
  }
  async function remove() {
    if (!current || !confirm('Delete this idea? (Its history is kept.)')) return;
    try { await xapi.deleteIdea(m, current.key); onOpen(null); onChanged(); } catch (e) { error = e instanceof ApiError ? e.message : 'Could not delete.'; }
  }

  const STATUS: Record<string, string> = { note: 'jotted', checked: 'checked', 'test-drafted': 'test drafted', queued: 'waiting for a run', run: 'run' };
  const FIELDS: [keyof Prereg, string, string][] = [
    ['question', 'The question', 'One sentence anyone could answer yes or no.'],
    ['prediction', 'What we should see if you are right', 'Say what gets counted or measured.'],
    ['positive_control', 'Positive control', 'Plant the effect on purpose: the test must find it.'],
    ['negative_control', 'Negative control', 'Where the effect cannot be: the test must find nothing.'],
    ['falsify', 'What would show it is wrong', 'Decide this now, before seeing the result.'],
  ];
</script>

<section class="ideas">
  {#if current}
    <button type="button" class="back" onclick={() => onOpen(null)}>‹ All ideas</button>
    <article class="idea">
      <p class="meta">{current.author} · {ago(current.ts_ms)} · <span class="status">{STATUS[current.data.status ?? 'note']}</span></p>
      <blockquote>{current.data.text}</blockquote>
      {#if current.data.crop}<CropView {m} crop={current.data.crop} label={`Crop of ${current.data.crop.page}`} maxHeight="36dvh" />{/if}
      {#if current.data.composition}<p>Lab build: <a href={`#/m/${encodeURIComponent(m)}/lab/${encodeURIComponent(current.data.composition)}`}>{current.data.composition}</a></p>{/if}

      <div class="steps">
        <div class="step">
          <h3><span class="num">1</span> Check my idea</h3>
          <p class="hint">Looks through what has been tested and read so far, so you can see what's already known before you decide.</p>
          <button type="button" class="ghost" disabled={checking} onclick={check}>{checking ? 'Looking…' : hits ? 'Look again' : 'Check my idea'}</button>
          {#if hits}
            {#if hits.length}
              <ul class="hits">
                {#each hits as h (h.key)}
                  <li><b>{h.title}</b>{#if h.status}{' '}<span class="st">{h.status}</span>{/if}{#if h.snippet}<br /><span class="snip">{h.snippet}</span>{/if}{#if isUrl(h.source)}{' '}<a href={h.source} target="_blank" rel="noopener">source</a>{/if}</li>
                {/each}
              </ul>
              {#if via === 'findings'}<p class="fine">From the findings list (the knowledge base is not connected yet).</p>{/if}
            {:else}
              <p class="hint">Nothing close found. That can mean nobody has tested it yet.</p>
            {/if}
          {/if}
        </div>

        <div class="step">
          <h3><span class="num">2</span> Make this a test</h3>
          {#if !draft}
            <p class="hint">Drafts a plain-words plan (a preregistration): what we'd measure, the checks that keep it honest, and what would prove it wrong.</p>
            <button type="button" class="ghost" onclick={makeTest}>Draft the test</button>
          {:else}
            {#each FIELDS as [k, label, help]}
              <label class="field">{label}<small>{help}</small><textarea rows="3" bind:value={draft[k]}></textarea></label>
            {/each}
            <div class="row">
              <button type="button" class="ghost" disabled={busy} onclick={() => saveTest(false)}>Save draft</button>
              <button type="button" class="primary" disabled={busy} onclick={() => saveTest(true)}>Send to the coordinator</button>
            </div>
            {#if current.data.status === 'queued'}<p class="ok" role="status">Saved for the coordinator to pick up and run.</p>{/if}
          {/if}
        </div>

        <div class="step">
          <h3><span class="num">3</span> Take it with you</h3>
          <div class="row">
            <button type="button" class="ghost" onclick={download}>Export .md</button>
            <button type="button" class="ghost" onclick={copy}>{copied ? 'Copied' : 'Copy markdown'}</button>
          </div>
          <p class="fine">File name for the research repo: <code>docs/ideas/{ideaFileName(current)}</code></p>
        </div>
      </div>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      {#if current.author === me}<button type="button" class="danger" onclick={remove}>Delete idea</button>{/if}
    </article>
  {:else}
    <div class="new">
      <label class="field big">New idea<textarea rows="4" bind:value={text} placeholder="What did you notice? What might be going on?"></textarea></label>
      <div class="seg" role="radiogroup" aria-label="Attach">
        {#each [['none', 'Just text'], ['crop', 'A page crop'], ['lab', 'A Lab build']] as [v, l]}
          <button type="button" role="radio" aria-checked={attach === v} class:on={attach === v} onclick={() => (attach = v as typeof attach)}>{l}</button>
        {/each}
      </div>
      {#if attach === 'crop'}
        <label class="field">Page<select bind:value={pickPage} onchange={() => { corners = []; crop = null; }}>{#each pages as p (p.page)}<option value={p.page}>{p.label}</option>{/each}</select></label>
        {#if pickPage}
          <p class="hint">Tap two opposite corners of the part you mean.</p>
          <CropView {m} crop={{ page: pickPage, x: 0, y: 0, w: 1, h: 1 }} markers={corners} interactive onTap={corner} onMarker={() => { corners = []; crop = null; }} label="Whole page: tap two corners" maxHeight="50dvh" />
          {#if crop}<p class="ok">Crop set ({Math.round(crop.w * 100)}% × {Math.round(crop.h * 100)}% of the page).</p>{/if}
        {/if}
      {:else if attach === 'lab'}
        {#if comps.length}
          <label class="field">Your build<select bind:value={composition}><option value={null}>Choose…</option>{#each comps as c (c.key)}<option value={c.key}>{c.data.name} · {ago(c.ts_ms)}</option>{/each}</select></label>
        {:else}<p class="hint">No symbol builds yet. Save one in the lab view, then attach it here.</p>{/if}
      {/if}
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <button type="button" class="primary wide" disabled={!text.trim() || busy} onclick={create}>Save idea</button>
    </div>

    <h3>Your ideas</h3>
    {#if !mine.length}<p class="hint">None yet. Ideas you save here can be checked against what's known and turned into a test.</p>{/if}
    <ul class="list">
      {#each mine as i (i.key)}
        <li><button type="button" onclick={() => onOpen(i.key)}>
          <span class="t">{i.data.title || ideaTitle(i.data.text)}</span>
          <span class="meta">{ago(i.ts_ms)} · {STATUS[i.data.status ?? 'note']}{i.data.crop ? ` · ${i.data.crop.page}` : ''}</span>
        </button></li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .ideas { display: grid; gap: 12px; max-width: 760px; margin: 0 auto; }
  .back { justify-self: start; min-height: 44px; padding: 0 4px; border: 0; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  .new, .idea { display: grid; gap: 10px; }
  .field { display: grid; gap: 4px; color: var(--muted); font-size: 0.9rem; }
  .field small { font-size: 0.8rem; }
  .field.big { font-size: 1rem; color: var(--text); font-weight: 600; }
  textarea, select { font: inherit; font-weight: 400; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 10px; min-height: 48px; width: 100%; box-sizing: border-box; }
  .seg { display: grid; grid-template-columns: repeat(3, 1fr); border: 1px solid var(--line); border-radius: 12px; overflow: hidden; }
  .seg button { min-height: 48px; border: 0; background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.9rem; cursor: pointer; }
  .seg button + button { border-left: 1px solid var(--line); }
  .seg button.on { background: var(--accent); color: var(--on-accent); font-weight: 700; }
  h3 { margin: 6px 0 0; font-size: 1.05rem; display: flex; align-items: center; gap: 8px; }
  .num { display: inline-grid; place-items: center; width: 26px; height: 26px; border-radius: 13px; background: var(--panel-2); border: 1px solid var(--line); font-size: 0.85rem; }
  .hint, .fine, .meta { margin: 0; color: var(--muted); font-size: 0.9rem; }
  .fine { font-size: 0.8rem; }
  .ok { margin: 0; color: #9be3b4; }
  .err { margin: 0; color: #ffb4a8; }
  blockquote { margin: 0; padding: 12px 14px; border-left: 3px solid var(--human); background: var(--panel); border-radius: 0 12px 12px 0; white-space: pre-wrap; line-height: 1.5; }
  .status { font-weight: 700; color: var(--text); }
  .steps { display: grid; gap: 10px; }
  .step { display: grid; gap: 8px; padding: 12px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  .step h3 { margin: 0; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
  button.primary, button.ghost, button.danger { min-height: 48px; padding: 0 16px; border-radius: 12px; font: inherit; font-weight: 700; cursor: pointer; }
  button.primary { background: var(--accent); color: var(--on-accent); border: 1px solid var(--accent); }
  button.ghost { background: var(--panel-2); color: var(--text); border: 1px solid var(--line); font-weight: 600; justify-self: start; }
  button.danger { background: none; color: var(--muted); border: 1px solid var(--line); justify-self: start; font-weight: 500; }
  button:disabled { opacity: 0.4; cursor: default; }
  .wide { width: 100%; }
  .hits { margin: 0; padding: 0; list-style: none; display: grid; gap: 6px; }
  .hits li { background: var(--panel-2); border-radius: 10px; padding: 8px 10px; font-size: 0.9rem; }
  .snip { color: var(--muted); }
  .st { font-size: 0.75rem; border: 1px solid var(--line); border-radius: 6px; padding: 0 4px; }
  .list { margin: 0; padding: 0; list-style: none; display: grid; gap: 6px; }
  .list button { width: 100%; min-height: 60px; text-align: left; display: grid; gap: 2px; padding: 10px 12px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel); color: var(--text); font: inherit; cursor: pointer; }
  .t { font-weight: 600; }
  a { color: var(--accent); }
  code { font-size: 0.8rem; overflow-wrap: anywhere; }
  button:focus-visible, textarea:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
