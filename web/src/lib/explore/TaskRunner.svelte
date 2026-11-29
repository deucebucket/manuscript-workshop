<script lang="ts">
  /** One investigation: the question, the hands-on part, saving, then the comparison. */
  import { api, ApiError, type NewAnnotation, type RecordView } from '../api';
  import type { Composition } from '../lab';
  import { extraView } from '../extras';
  import CropView from './CropView.svelte';
  import Reveal from './Reveal.svelte';
  import { saveAnnotation, store } from './api';
  import { EXPLORE_TAG, runId, taskOf, taskTag, type NoteRow } from './progress';
  import { explain, KIND_ICON, KIND_LABEL, ago } from './explain';
  import type { Pt } from './reveal';
  import type { Answer, Concept, Task } from './types';

  let { m, task, me, myNotes, concepts, onSaved, onNext, onBack }: {
    m: string; task: Task; me: string; myNotes: NoteRow[]; concepts: Concept[];
    onSaved: () => void; onNext: (() => void) | null; onBack: () => void;
  } = $props();

  const t = $derived(task.data);
  /** Earlier answers to this task, newest run first. */
  const earlier = $derived.by(() => {
    const rows = myNotes.filter((n) => taskOf(n) === task.key);
    const runs = new Map<string, NoteRow[]>();
    for (const n of rows) {
      const r = typeof n.fields?.run === 'string' ? (n.fields.run as string) : `id${n.id}`;
      runs.set(r, [...(runs.get(r) ?? []), n]);
    }
    return [...runs.values()].sort((a, b) => b[0].created_ms - a[0].created_ms);
  });

  let phase = $state<'answer' | 'revealed'>('answer');
  let markers = $state<Pt[]>([]);
  let count = $state(0);
  let countTouched = $state(false);
  let choice = $state<string | null>(null);
  let reasons = $state<string[]>([]);
  let why = $state('');
  let composition = $state<string | null>(null);
  let comps = $state<RecordView<Composition>[]>([]);
  let saving = $state(false);
  let error = $state<string | null>(null);
  let queued = $state(false);
  let answer = $state<Answer | null>(null);

  // Starting a different task clears everything.
  $effect(() => {
    task.key;
    phase = 'answer'; markers = []; count = 0; countTouched = false; choice = null; reasons = []; why = ''; composition = null;
    error = null; queued = false; answer = null;
  });

  // Count it: taps add to the count until the stepper is touched.
  $effect(() => { if (t.kind === 'count' && !countTouched) count = markers.length; });

  const buildKey = $derived(`ws-explore-build:${m}:${task.key}`);
  $effect(() => {
    if (t.kind !== 'build') return;
    const since = store.get<number>(buildKey) ?? 0;
    api.compositions(m).then((cs) => {
      comps = cs.filter((c) => c.author === me && c.ts_ms >= since - 60_000).sort((a, b) => b.ts_ms - a.ts_ms);
      if (!composition && comps[0] && since) composition = comps[0].key;
    }, () => {});
  });

  // The view that builds signs from parts, when this build has one.
  const labView = extraView('lab');
  function openLab() {
    const r = t.region;
    try { sessionStorage.setItem('ws-lab-crop', JSON.stringify({ m, page: r.page, x: r.x, y: r.y, w: r.w, h: r.h })); } catch { /* no storage */ }
    store.set(buildKey, Date.now());
    location.hash = `#/m/${encodeURIComponent(m)}/lab`;
  }

  const options = $derived(t.compare?.options?.length ? t.compare.options : ['Same', 'Different', 'Not sure']);
  const reasonList = $derived(t.compare?.reasons ?? []);
  const canSave = $derived(
    t.kind === 'spot' ? true : t.kind === 'count' ? count >= 0 : t.kind === 'compare' ? !!choice : !!composition,
  );

  async function save() {
    if (saving) return;
    saving = true; error = null; queued = false;
    try {
      const page = await api.page(m, t.region.page);
      const image = page.image.sha256;
      const run = runId();
      const tags = [EXPLORE_TAG, taskTag(task.key)];
      const rect = { image, shape: { type: 'rect' as const, x: t.region.x, y: t.region.y, w: t.region.w, h: t.region.h } };
      const notes: NewAnnotation[] = [];
      if (t.kind === 'spot') {
        const tag = t.spot?.tag ?? 'spotted';
        for (const p of markers) notes.push({ kind: 'tag', body: t.spot?.label ?? tag, tags: [...tags, tag], region: { image, shape: { type: 'point', x: p.x, y: p.y } }, fields: { task: task.key, run } });
        if (!markers.length) notes.push({ kind: 'note', body: `Looked for ${t.spot?.label ?? tag}: found none here.`, tags, region: rect, fields: { task: task.key, run, count: 0 } });
      } else if (t.kind === 'count') {
        notes.push({ kind: 'note', body: `Counted ${count} ${t.count?.unit ?? ''}`.trim(), tags: t.count?.tag ? [...tags, t.count.tag] : tags, region: rect,
          fields: { task: task.key, run, count, points: markers.map((p) => `${p.x.toFixed(4)},${p.y.toFixed(4)}`) } });
      } else if (t.kind === 'compare') {
        const o = t.compare!.other;
        notes.push({ kind: 'note', body: `${t.compare?.question ?? 'Same or different?'} ${choice}.${why.trim() ? ` ${why.trim()}` : ''}`, tags: [...tags, 'compare'], region: rect,
          fields: { task: task.key, run, answer: choice, reasons, why: why.trim() || null, other: `${o.page} ${o.x},${o.y},${o.w},${o.h}` } });
      } else {
        notes.push({ kind: 'note', body: `Built this sign from parts: composition ${composition}.`, tags: [...tags, 'build'], region: rect, fields: { task: task.key, run, composition } });
      }
      let anyQueued = false;
      for (const a of notes) if ((await saveAnnotation(m, t.region.page, a)) === null) anyQueued = true;
      queued = anyQueued;
      answer = { markers: [...markers], count: t.kind === 'count' ? count : t.kind === 'spot' ? markers.length : null, choice, reasons: [...reasons], why, composition };
      phase = 'revealed';
      store.del(buildKey);
      onSaved();
      requestAnimationFrame(() => document.querySelector('.runner .reveal')?.scrollIntoView({ behavior: 'smooth', block: 'start' }));
    } catch (e) {
      error = e instanceof ApiError ? e.message : 'Could not save. Check the connection and try again.';
    } finally { saving = false; }
  }

  /** Show the comparison for an earlier run without answering again. */
  function showEarlier(run: NoteRow[]) {
    const f = run[0].fields ?? {};
    const pts = run.filter((n) => n.kind === 'tag' && n.x !== null && n.y !== null).map((n) => ({ x: n.x!, y: n.y! }));
    const pointsField = Array.isArray(f.points) ? (f.points as string[]).map((s) => { const [x, y] = s.split(',').map(Number); return { x, y }; }) : [];
    answer = {
      markers: pts.length ? pts : pointsField,
      count: typeof f.count === 'number' ? f.count : t.kind === 'spot' ? pts.length : null,
      choice: typeof f.answer === 'string' ? f.answer : null,
      reasons: Array.isArray(f.reasons) ? (f.reasons as string[]) : [],
      why: typeof f.why === 'string' ? f.why : '',
      composition: typeof f.composition === 'string' ? f.composition : null,
    };
    markers = answer.markers;
    phase = 'revealed';
  }

  const conceptTitle = (k: string) => concepts.find((c) => c.key === k)?.data.title ?? k;
  const toggleReason = (r: string) => (reasons = reasons.includes(r) ? reasons.filter((x) => x !== r) : [...reasons, r]);
</script>

<article class="runner">
  <button type="button" class="back" onclick={onBack}>‹ All investigations</button>
  <header>
    <span class="kind k-{t.kind}"><span aria-hidden="true">{KIND_ICON[t.kind]}</span> {KIND_LABEL[t.kind]}</span>
    <span class="page">page {t.region.page}</span>
  </header>
  <h2>{t.title}</h2>
  <p class="why"><span class="why-label">What we're trying to learn:</span> {t.why}</p>
  {#if t.concepts?.length}
    <div class="chips" aria-label="Words used here">
      {#each t.concepts as k}<button type="button" class="chip" onclick={() => explain(k)}>{conceptTitle(k)}?</button>{/each}
    </div>
  {/if}

  {#if earlier.length && phase === 'answer'}
    <div class="earlier">
      <span>You did this {ago(earlier[0][0].created_ms)}{earlier.length > 1 ? ` (${earlier.length} times)` : ''}.</span>
      <button type="button" onclick={() => showEarlier(earlier[0])}>See how it compared</button>
    </div>
  {/if}

  {#if t.prompt}<p class="prompt">{t.prompt}</p>{/if}

  <div class="visual">
  {#if t.kind === 'compare' && t.compare}
    <div class="pair">
      <figure><CropView {m} crop={t.region} label="First crop" maxHeight="40dvh" /><figcaption>A · {t.region.page}</figcaption></figure>
      <figure><CropView {m} crop={t.compare.other} label="Second crop" maxHeight="40dvh" /><figcaption>B · {t.compare.other.page}</figcaption></figure>
    </div>
  {:else}
    <CropView {m} crop={t.region} {markers} zoomable interactive={phase === 'answer' && (t.kind === 'spot' || t.kind === 'count')}
              onTap={(p) => (markers = [...markers, p])} onMarker={(i) => (markers = markers.filter((_, j) => j !== i))}
              label={t.kind === 'spot' || t.kind === 'count' ? 'Page crop: tap to mark, tap a mark to remove it' : 'Page crop'} />
  {/if}
  </div>

  {#if phase === 'answer'}
    <div class="work">
      {#if t.kind === 'spot'}
        <div class="row">
          <span class="tally"><b>{markers.length}</b> marked</span>
          <button type="button" class="ghost" disabled={!markers.length} onclick={() => (markers = markers.slice(0, -1))}>Undo</button>
          <button type="button" class="ghost" disabled={!markers.length} onclick={() => (markers = [])}>Clear</button>
        </div>
        <p class="hint">Tap each one on the picture. Tap a mark again to remove it. None here? Save with zero.</p>
      {:else if t.kind === 'count'}
        <div class="stepper" role="group" aria-label={`Your count of ${t.count?.unit ?? 'things'}`}>
          <button type="button" aria-label="One fewer" disabled={count <= 0} onclick={() => { countTouched = true; count = Math.max(0, count - 1); }}>−</button>
          <output aria-live="polite"><b>{count}</b><span>{t.count?.unit ?? ''}</span></output>
          <button type="button" aria-label="One more" onclick={() => { countTouched = true; count += 1; }}>+</button>
        </div>
        <p class="hint">Tap each one on the picture to keep your place (each tap adds one), or use − and +.</p>
      {:else if t.kind === 'compare'}
        <p class="q">{t.compare?.question ?? 'Are these the same sign?'}</p>
        <div class="options" role="radiogroup" aria-label="Your answer">
          {#each options as o}<button type="button" role="radio" aria-checked={choice === o} class:on={choice === o} onclick={() => (choice = o)}>{o}</button>{/each}
        </div>
        {#if reasonList.length}
          <p class="q small">What made you say that? (any)</p>
          <div class="chips">{#each reasonList as r}<button type="button" class="chip" class:on={reasons.includes(r)} aria-pressed={reasons.includes(r)} onclick={() => toggleReason(r)}>{r}</button>{/each}</div>
        {/if}
        <label class="why-box">In your own words (optional)<textarea rows="2" bind:value={why} placeholder="What do you notice?"></textarea></label>
      {:else}
        {#if t.build?.hint}<p class="hint">{t.build.hint}</p>{/if}
        {#if labView}<button type="button" class="primary wide" onclick={openLab}>Open the {labView.label.toLowerCase()} with this crop</button>
        {:else}<p class="hint">Building a sign needs a lab view, which this workshop does not include.</p>{/if}
        {#if comps.length}
          <label class="why-box">Your build
            <select bind:value={composition}>
              {#each comps as c}<option value={c.key}>{c.data.name} · {ago(c.ts_ms)}</option>{/each}
            </select>
          </label>
        {:else}
          <p class="hint">Save your composition in the Lab, then come back here to attach it.</p>
        {/if}
      {/if}
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <button type="button" class="primary wide save" disabled={!canSave || saving} onclick={save}>{saving ? 'Saving…' : 'Save my answer'}</button>
      <p class="fine">Saved as your notes on page {t.region.page} (tagged <code>{taskTag(task.key)}</code>). The comparison appears after you save.</p>
    </div>
  {:else if answer}
    {#if queued}<p class="queued" role="status">You're offline: your answer is kept on this device and will be saved when the connection is back.</p>{/if}
    <Reveal {m} {task} {answer} />
    <div class="row end">
      <button type="button" class="ghost" onclick={() => { phase = 'answer'; markers = []; choice = null; reasons = []; why = ''; countTouched = false; }}>Do it again</button>
      {#if onNext}<button type="button" class="primary" onclick={onNext}>Next investigation ›</button>{/if}
    </div>
  {/if}
</article>

<style>
  .runner { display: grid; gap: 12px; max-width: 760px; margin: 0 auto; }
  .back { justify-self: start; min-height: 44px; padding: 0 4px; border: 0; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  header { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .kind { font-size: 0.8rem; font-weight: 700; letter-spacing: 0.02em; padding: 4px 10px; border-radius: 999px; background: var(--panel-2); border: 1px solid var(--line); }
  .page { color: var(--muted); font-size: 0.85rem; }
  h2 { margin: 0; font-size: 1.3rem; line-height: 1.25; }
  .why { margin: 0; font-size: 1.02rem; line-height: 1.5; padding: 10px 12px; border-left: 3px solid var(--accent); background: var(--panel); border-radius: 0 10px 10px 0; }
  .why-label { color: var(--muted); }
  .prompt { margin: 0; font-weight: 600; }
  .chips { display: flex; gap: 6px; flex-wrap: wrap; }
  .chip { min-height: 40px; padding: 0 12px; border-radius: 999px; border: 1px dashed var(--line); background: transparent; color: var(--text); font: inherit; font-size: 0.88rem; cursor: pointer; }
  .chip.on { background: var(--accent); color: var(--on-accent); border-style: solid; border-color: var(--accent); }
  .earlier { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; background: var(--panel); border: 1px solid var(--line); border-radius: 12px; padding: 8px 12px; color: var(--muted); }
  .earlier button { min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; padding: 0 12px; cursor: pointer; }
  .pair { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .pair figure { margin: 0; display: grid; gap: 4px; }
  .pair figcaption { text-align: center; font-weight: 700; color: var(--muted); }
  .work { display: grid; gap: 10px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .row.end { justify-content: flex-end; }
  .tally { flex: 1; font-size: 1.05rem; }
  .tally b { font-size: 1.5rem; }
  .hint, .fine { margin: 0; color: var(--muted); font-size: 0.9rem; }
  .fine { font-size: 0.8rem; }
  button.primary, button.ghost { min-height: 48px; padding: 0 18px; border-radius: 12px; font: inherit; font-weight: 700; cursor: pointer; }
  button.primary { background: var(--accent); color: var(--on-accent); border: 1px solid var(--accent); }
  button.ghost { background: var(--panel-2); color: var(--text); border: 1px solid var(--line); font-weight: 600; }
  button:disabled { opacity: 0.4; cursor: default; }
  .wide { width: 100%; }
  .save { min-height: 56px; font-size: 1.05rem; }
  .stepper { display: grid; grid-template-columns: 72px 1fr 72px; gap: 10px; align-items: center; }
  .stepper button { height: 64px; border-radius: 16px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 2rem; cursor: pointer; }
  .stepper output { display: grid; justify-items: center; }
  .stepper output b { font-size: 2.4rem; line-height: 1; }
  .stepper output span { color: var(--muted); font-size: 0.85rem; }
  .q { margin: 0; font-weight: 600; }
  .q.small { font-weight: 500; color: var(--muted); font-size: 0.9rem; }
  .options { display: grid; grid-template-columns: repeat(auto-fit, minmax(96px, 1fr)); gap: 8px; }
  .options button { min-height: 56px; border-radius: 14px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 700; cursor: pointer; }
  .options button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
  .why-box { display: grid; gap: 4px; color: var(--muted); font-size: 0.9rem; }
  textarea, select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 10px; min-height: 48px; box-sizing: border-box; width: 100%; }
  .err { margin: 0; color: #ffb4a8; }
  .queued { margin: 0; padding: 10px 12px; border-radius: 10px; background: var(--panel-2); border: 1px solid var(--accent); }
  code { font-size: 0.8rem; }
  button:focus-visible, textarea:focus-visible, select:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  /* Short and wide (tabletop, cover landscape): picture left, question and controls right. */
  @media (min-width: 700px) and (max-height: 600px) {
    .runner { max-width: none; grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr); column-gap: 16px; align-items: start; }
    .runner > :global(*) { grid-column: 2; }
    .visual { grid-column: 1; grid-row: 1 / span 30; position: sticky; top: 0; }
    .visual :global(.crop) { --maxh: calc(100dvh - 150px) !important; }
    .pair { grid-template-columns: 1fr 1fr; }
  }
</style>
