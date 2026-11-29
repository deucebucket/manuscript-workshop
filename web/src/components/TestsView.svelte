<script lang="ts">
  import { api, ApiError, type TestDetail, type TestSummary, type Manuscript } from '../lib/api';
  import { renderMarkdown } from '../lib/markdown';
  import { numberRows, VERDICT_LABEL } from '../lib/research';
  import BarChart from './BarChart.svelte';
  import KnownDrawer from './KnownDrawer.svelte';

  let { m, manuscript, t, findingsCount, pagesCount }: {
    m: string; manuscript: Manuscript | null; t: string | null; findingsCount: number; pagesCount: number;
  } = $props();

  let tests = $state<TestSummary[]>([]);
  let detail = $state<TestDetail | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let open = $state<Record<string, boolean>>({});

  const base = $derived(`#/m/${encodeURIComponent(m)}`);
  const testHref = (k: string) => `${base}/tests/${encodeURIComponent(k)}`;
  const pageHref = (p: string) => `${base}/p/${encodeURIComponent(p)}`;
  const isUrl = (s: string | null) => !!s && /^https?:\/\//.test(s);
  const counts = $derived(tests.reduce((acc, x) => { const v = x.result?.data.verdict ?? 'none'; acc[v] = (acc[v] ?? 0) + 1; return acc; }, {} as Record<string, number>));

  $effect(() => {
    const mm = m;
    loading = true; error = null;
    api.tests(mm).then((x) => { if (mm === m) { tests = x; loading = false; } }, (e) => { error = String(e); loading = false; });
  });
  $effect(() => {
    const [mm, tt] = [m, t];
    detail = null;
    if (!tt) return;
    api.test(mm, tt).then((d) => { if (tt === t) detail = d; }, (e) => (error = e instanceof ApiError ? e.message : String(e)));
  });
  const when = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
</script>

<div class="view">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if t}
    <p><a href={`${base}/tests`}>&lsaquo; All tests</a></p>
    {#if detail}
      {@const d = detail.test.data}
      <h2>{d.name}</h2>
      <p class="muted">{d.round ? `Round ${d.round} · ` : ''}{#if d.source}{#if isUrl(d.source)}<a href={d.source} target="_blank" rel="noopener noreferrer">source report</a>{:else}<code>{d.source}</code>{/if}{/if}</p>
      {#if detail.result}
        {@const r = detail.result.data}
        <section class="result v-{r.verdict}">
          <h3>Whole manuscript: <span class="verdict">{VERDICT_LABEL[r.verdict]}</span></h3>
          {#if numberRows(r).length}<dl>{#each numberRows(r) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>{/if}
          {#if r.chart}<BarChart chart={r.chart} />{/if}
          <div class="md">{@html renderMarkdown(r.summary)}</div>
        </section>
      {/if}
      {#if d.round && /^[0-9]+[a-z]?$/.test(d.round)}<KnownDrawer kind="test" value={d.round} label={`round ${d.round}`} />
      {:else}<KnownDrawer kind="finding" value={d.name.slice(0, 300)} label="this test" />{/if}
      <section><h3>What it asks and how it works</h3><div class="md">{@html renderMarkdown(d.explanation || '_Not given._')}</div></section>
      <section><h3>Controls</h3><div class="md">{@html renderMarkdown(d.controls || '_Not given._')}</div></section>
      <section><h3>Pass / fail rule</h3><div class="md">{@html renderMarkdown(d.rule || '_Not given._')}</div></section>
      {#if detail.page_results.length}
        <section>
          <h3>Per-page results ({detail.page_results.length})</h3>
          <div class="tablewrap"><table>
            <thead><tr><th>Page</th><th>Verdict</th><th>Numbers</th></tr></thead>
            <tbody>
              {#each detail.page_results as pr (pr.key)}
                <tr><td><a href={pageHref(pr.page!)}>{pr.page}</a></td><td>{VERDICT_LABEL[pr.data.verdict]}</td>
                  <td>{numberRows(pr.data).map(([k, v]) => `${k} ${v}`).join(' · ')}</td></tr>
              {/each}
            </tbody>
          </table></div>
        </section>
      {/if}
      {#if detail.history.length > 1}
        <section>
          <h3>Runs ({detail.history.length})</h3>
          <ul class="hist">{#each [...detail.history].reverse() as h}<li>v{h.version} · {when(h.ts_ms)} · {VERDICT_LABEL[h.data.verdict]} · {h.author}</li>{/each}</ul>
        </section>
      {/if}
    {:else if !error}<p class="muted">Loading…</p>{/if}
  {:else}
    <h2>{manuscript?.title ?? m}</h2>
    <p class="muted">{pagesCount} pages · {tests.length} tests · {findingsCount} findings · <a href={`${base}/research`}>research findings</a></p>
    {#if tests.length}
      <p class="tally">{#each Object.entries(counts) as [v, n]}<span class="chip v-{v}">{n} {v === 'none' ? 'no result' : VERDICT_LABEL[v as keyof typeof VERDICT_LABEL]}</span>{/each}</p>
    {/if}
    {#if loading}<p class="muted">Loading…</p>{:else if tests.length === 0}
      <p class="muted">No tests are recorded for this manuscript yet. Tests and their results are added through the agent API (see the sync tool docs).</p>
    {/if}
    {#each tests as x (x.key)}
      {@const r = x.result?.data}
      <article class="test v-{r?.verdict ?? 'none'}">
        <header>
          <h3><a href={testHref(x.key)}>{x.test.data.name}</a></h3>
          <span class="verdict">{r ? VERDICT_LABEL[r.verdict] : 'no result'}</span>
        </header>
        <p class="muted small">{x.test.data.round ? `Round ${x.test.data.round}` : ''}{x.pages_with_results ? ` · per-page results on ${x.pages_with_results} pages` : ''}</p>
        {#if r && numberRows(r).length}<dl>{#each numberRows(r).slice(0, 6) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>{/if}
        {#if r?.chart}<BarChart chart={r.chart} />{/if}
        <button type="button" class="more" aria-expanded={!!open[x.key]} onclick={() => (open[x.key] = !open[x.key])}>{open[x.key] ? 'Hide' : 'What it asks, controls, verdict'}</button>
        {#if open[x.key]}
          <div class="md">{@html renderMarkdown(x.test.data.explanation)}</div>
          {#if r}<h4>Verdict</h4><div class="md">{@html renderMarkdown(r.summary)}</div>{/if}
          <p><a href={testHref(x.key)}>Full test page &rsaquo;</a></p>
        {/if}
      </article>
    {/each}
  {/if}
</div>

<style>
  .view { height: 100%; overflow-y: auto; padding: 12px 16px 40px; box-sizing: border-box; max-width: 980px; margin: 0 auto; }
  h2 { margin: 8px 0 4px; font-size: 1.3rem; }
  h3 { margin: 12px 0 6px; font-size: 1rem; }
  h4 { margin: 8px 0 2px; font-size: 0.9rem; }
  a { color: var(--focus); }
  .muted { color: var(--muted); } .small { font-size: 0.8rem; margin: 2px 0; }
  .error { background: #4a1d17; color: #ffd6cf; padding: 10px; border-radius: 10px; }
  .tally { display: flex; gap: 6px; flex-wrap: wrap; }
  .chip { --c: var(--muted); font-size: 0.78rem; border: 1px solid var(--c); border-radius: 999px; padding: 2px 10px; }
  .test, .result { --c: var(--muted); border: 1px solid var(--line); border-left: 4px solid var(--c); border-radius: 10px; padding: 8px 12px; margin: 10px 0; background: var(--panel); }
  .v-pass { --c: #5fd38d; } .v-fail { --c: #e0644f; } .v-mixed { --c: #c9a0ff; } .v-inconclusive { --c: var(--accent); } .v-info { --c: #7aa7c7; }
  .test header { display: flex; gap: 8px; align-items: baseline; justify-content: space-between; }
  .test h3 { margin: 4px 0; }
  .verdict { flex: none; font-size: 0.7rem; text-transform: uppercase; color: #111; background: var(--c); border-radius: 6px; padding: 2px 6px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 2px 12px; margin: 6px 0; font-size: 0.85rem; }
  dt { color: var(--muted); } dd { margin: 0; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
  .more { min-height: 40px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; padding: 0 12px; }
  .md { font-size: 0.9rem; overflow-wrap: anywhere; }
  .md :global(p) { margin: 0.45em 0; line-height: 1.5; }
  .md :global(.md-table), .tablewrap { overflow-x: auto; }
  .md :global(table), table { border-collapse: collapse; font-size: 0.8rem; }
  .md :global(td), .md :global(th), td, th { border: 1px solid var(--line); padding: 3px 6px; text-align: left; }
  .md :global(a) { color: var(--focus); }
  .hist { font-size: 0.85rem; }
  button:focus-visible, a:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
