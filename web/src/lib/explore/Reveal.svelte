<script lang="ts">
  import { isUrl } from './explain';
  /** After an answer: how it compares with the transcription, other notes, counts, and what is known. */
  import { api, type Finding, type TextLine } from '../api';
  import { thumbSvg, type SymbolSet } from '../lab';
  import FindingCard from '../../components/FindingCard.svelte';
  import CropView from './CropView.svelte';
  import { findingsByKey, kbSearch, xapi, type KbHit } from './api';
  import { countMatches, countSentence, highlightParts, lineStarts, linesInCrop, matchPoints, inCrop, type Pt } from './reveal';
  import type { Answer, Task } from './types';

  let { m, task, answer }: { m: string; task: Task; answer: Answer } = $props();
  const t = $derived(task.data);
  const rv = $derived(t.reveal ?? {});

  let lines = $state<TextLine[] | null>(null);
  let refNotes = $state<(Pt & { label: string; author: string })[] | null>(null);
  let pageCount = $state<{ value: number | null; author: string | null; note: string | null } | null>(null);
  let cited = $state<Finding[]>([]);
  let kb = $state<{ hits: KbHit[]; via: string } | null>(null);
  let symbols = $state<{ key: string; name: string; svg: string }[]>([]);
  let aspect = $state(0.72);

  $effect(() => {
    const tk = task;
    const d = tk.data, r = d.reveal ?? {};
    api.page(m, d.region.page).then((p) => (aspect = p.image.width / p.image.height), () => {});
    if (r.text) {
      api.pageText(m, d.region.page).then((ls) => {
        const want = r.text?.layer;
        const layer = (want ? ls.find((l) => l.layer === want) : undefined) ?? ls[0];
        lines = layer ? linesInCrop(layer.lines, d.region) : [];
      }, () => (lines = []));
    }
    if (r.notes) {
      xapi.notes(m).then((ns) => {
        refNotes = ns
          .filter((n) => n.page === d.region.page && n.tags.includes(r.notes!.tag) && n.x !== null && n.y !== null && !n.tags.includes('explore'))
          .map((n) => ({ x: n.x!, y: n.y!, label: n.body.replace(/^\[[^\]]*\]\s*/, '').slice(0, 90), author: n.author }))
          .filter((p) => inCrop(p, d.region));
      }, () => (refNotes = []));
    }
    if (r.count_field) {
      api.counts(m, d.region.page).then((c) => {
        const f = c.fields.find((x) => x.field === r.count_field || x.name === r.count_field);
        pageCount = f ? { value: f.value, author: f.author, note: f.note } : null;
      }, () => (pageCount = null));
    }
    findingsByKey(m, r.findings ?? []).then((fs) => (cited = fs), () => {});
    if (d.kb_query) kbSearch(m, d.kb_query).then((x) => (kb = { hits: x.hits.filter((h) => !(r.findings ?? []).includes(h.key)).slice(0, 4), via: x.via }), () => {});
    if (r.symbols?.length) {
      api.symbols(m).then((sets: SymbolSet[]) => {
        const all = sets.flatMap((s) => s.items.map((i) => ({ key: `${s.id}:${i.id}`, name: i.name, svg: thumbSvg(i) })));
        symbols = (r.symbols ?? []).map((k) => all.find((x) => x.key === k)).filter((x): x is { key: string; name: string; svg: string } => !!x);
      }, () => {});
    }
  });

  const hlCount = $derived(lines && rv.text?.highlight ? countMatches(lines, rv.text.highlight) : null);
  const starts = $derived(lines && rv.text?.ref === 'line_start' ? lineStarts(lines) : null);
  const refs = $derived<(Pt & { label?: string })[]>(starts ?? refNotes ?? []);
  const match = $derived(refs.length && task.data.kind === 'spot' ? matchPoints(answer.markers, refs, t.region, aspect) : null);
  const myCount = $derived(answer.count ?? answer.markers.length);
  const svgUrl = (s: string) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(s)}`;
</script>

<section class="reveal" aria-label="How your answer compares">
  <h3>How it compares</h3>
  <p class="lede">The references below are other readings, not the truth. Where you differ, you may have seen something they missed.</p>

  {#if t.kind === 'spot' && refs.length}
    <CropView {m} crop={t.region} zoomable markers={answer.markers} {refs} hits={match?.matched.map(([, j]) => j) ?? []} label="Your marks (numbered) and the reference (dashed rings)" />
    <p class="legend"><span class="sw you"></span> your marks <span class="sw ref"></span> {starts ? 'line starts in the transcription' : rv.notes?.label ?? `notes tagged “${rv.notes?.tag}”`} (solid when you matched one)</p>
    {#if match}
      <div class="stat-row">
        <div class="stat"><b>{match.matched.length}</b><span>matched</span></div>
        <div class="stat"><b>{match.missed.length}</b><span>in the reference, not marked by you</span></div>
        <div class="stat"><b>{match.extra.length}</b><span>marked by you only</span></div>
      </div>
      {#if match.extra.length}<p class="hint">Your {match.extra.length === 1 ? 'extra mark is' : `${match.extra.length} extra marks are`} saved on the page. If you think the reference missed {match.extra.length === 1 ? 'it' : 'them'}, that is a finding worth a note.</p>{/if}
    {/if}
    {#if refNotes?.length}
      <ul class="refs">{#each refNotes as n, i}<li><span class="n">{i + 1}</span> {n.label}</li>{/each}</ul>
    {/if}
  {/if}

  {#if hlCount !== null}
    <div class="compare-count">
      <div class="stat"><b>{myCount}</b><span>you</span></div>
      <div class="stat"><b>{hlCount}</b><span>{rv.text?.highlight_label ?? 'in the transcription'}</span></div>
    </div>
    <p>{countSentence(myCount, hlCount, rv.text?.highlight_label ?? 'transcription')}</p>
  {/if}

  {#if pageCount && pageCount.value !== null && answer.count !== null}
    <div class="compare-count">
      <div class="stat"><b>{answer.count}</b><span>you</span></div>
      <div class="stat"><b>{pageCount.value}</b><span>{rv.count_field} on file{pageCount.author ? ` (${pageCount.author})` : ''}</span></div>
    </div>
    <p>{countSentence(answer.count, pageCount.value, `count on file`)}</p>
    {#if pageCount.note}<p class="note">Their counting rule: “{pageCount.note}”</p>{/if}
  {/if}

  {#if rv.answer}
    <div class="answer-box">
      {#if t.kind === 'compare'}<p>You said <b>{answer.choice ?? '—'}</b>{answer.reasons.length ? ` (${answer.reasons.join(', ')})` : ''}.</p>{/if}
      <p><b>{rv.answer.value}</b> — {rv.answer.label}{#if isUrl(rv.answer.source)}{' '}<a href={rv.answer.source} target="_blank" rel="noopener">source</a>{/if}</p>
    </div>
  {/if}

  {#if lines && lines.length}
    <details class="lines" open={!!rv.text?.highlight}>
      <summary>The transcription of these lines{rv.text?.highlight_label ? `, ${rv.text.highlight_label} marked` : ''}</summary>
      <ol>
        {#each lines as l}
          <li><span class="ln">{l.n}</span><span class="tx">{#each highlightParts(l.text, rv.text?.highlight) as p}{#if p.hit}<mark>{p.t}</mark>{:else}{p.t}{/if}{/each}</span></li>
        {/each}
      </ol>
    </details>
  {/if}

  {#if symbols.length}
    <div class="symbols">
      {#if answer.composition}<p>Your build is saved as composition <a href={`#/m/${encodeURIComponent(m)}/lab/${encodeURIComponent(answer.composition)}`}>{answer.composition}</a>. The traced references:</p>{/if}
      <div class="sym-row">
        {#each symbols as s}<figure><img src={svgUrl(s.svg)} alt={s.name} /><figcaption>{s.name}</figcaption></figure>{/each}
      </div>
    </div>
  {/if}

  {#if t.known?.length || cited.length || kb?.hits.length}
    <h3>What's known</h3>
    {#each t.known ?? [] as k}
      <p class="known">{k.text}{#if k.source}{' '}{#if isUrl(k.source)}<a href={k.source} target="_blank" rel="noopener">source</a>{:else}<span class="src">({k.source})</span>{/if}{/if}</p>
    {/each}
    {#each cited as f (f.key)}<FindingCard {f} />{/each}
    {#if kb?.hits.length}
      <h4>Related, from the {kb.via === 'kb' ? 'knowledge base' : 'findings'}</h4>
      <ul class="kb">
        {#each kb.hits as h (h.key)}
          <li><b>{h.title}</b>{#if h.status}{' '}<span class="st">{h.status}</span>{/if}<br /><span class="snip">{h.snippet}</span>{#if isUrl(h.source)}{' '}<a href={h.source} target="_blank" rel="noopener">source</a>{/if}</li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .reveal { display: grid; gap: 12px; }
  h3 { margin: 8px 0 0; font-size: 1.05rem; }
  h4 { margin: 4px 0 0; font-size: 0.95rem; color: var(--muted); }
  .lede, .hint, .note { margin: 0; color: var(--muted); font-size: 0.92rem; }
  .legend { margin: 0; font-size: 0.85rem; color: var(--muted); display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .sw { display: inline-block; width: 14px; height: 14px; border-radius: 50%; }
  .sw.you { background: var(--human); }
  .sw.ref { border: 2px dashed var(--agent); }
  .stat-row, .compare-count { display: grid; grid-template-columns: repeat(auto-fit, minmax(90px, 1fr)); gap: 8px; }
  .stat { background: var(--panel-2); border-radius: 12px; padding: 10px; display: grid; gap: 2px; text-align: center; }
  .stat b { font-size: 1.6rem; }
  .stat span { font-size: 0.78rem; color: var(--muted); }
  .refs { margin: 0; padding: 0; list-style: none; display: grid; gap: 4px; font-size: 0.88rem; }
  .refs .n { display: inline-grid; place-items: center; min-width: 22px; height: 22px; border-radius: 11px; border: 2px dashed var(--agent); font-size: 0.75rem; margin-right: 4px; }
  .answer-box { background: var(--panel-2); border-radius: 12px; padding: 10px 12px; }
  .answer-box p { margin: 4px 0; }
  .lines summary { cursor: pointer; min-height: 44px; display: flex; align-items: center; color: var(--muted); }
  .lines ol { margin: 0; padding: 0; list-style: none; display: grid; gap: 4px; font-family: ui-monospace, monospace; font-size: 0.9rem; }
  .lines li { display: flex; gap: 8px; }
  .ln { color: var(--muted); min-width: 2ch; text-align: right; }
  .tx { overflow-wrap: anywhere; }
  mark { background: var(--accent); color: var(--on-accent); border-radius: 3px; padding: 0 1px; }
  .sym-row { display: flex; gap: 10px; flex-wrap: wrap; }
  figure { margin: 0; background: var(--paper, #fbf7ec); border-radius: 10px; padding: 6px; width: 110px; text-align: center; }
  figure img { width: 96px; height: 96px; object-fit: contain; }
  figcaption { font-size: 0.75rem; color: #3a3128; }
  .known { margin: 0; line-height: 1.5; }
  .src { color: var(--muted); font-size: 0.85rem; }
  .kb { margin: 0; padding: 0; list-style: none; display: grid; gap: 8px; }
  .kb li { background: var(--panel-2); border-radius: 10px; padding: 8px 10px; font-size: 0.9rem; }
  .snip { color: var(--muted); }
  .st { font-size: 0.75rem; border: 1px solid var(--line); border-radius: 6px; padding: 0 4px; }
  a { color: var(--accent); }
</style>
