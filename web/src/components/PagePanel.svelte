<script lang="ts">
  import type { Finding, PageTest } from '../lib/api';
  import { renderMarkdown } from '../lib/markdown';
  import { numberRows, VERDICT_LABEL } from '../lib/research';
  import FindingCard from './FindingCard.svelte';
  import KnownDrawer from './KnownDrawer.svelte';
  import { INTERPRETATION_TAGS } from '../lib/kb';
  import { kb, setFreshEyes } from '../lib/kb.svelte';

  let { m, page = '', label, findings, tests, tab = $bindable('findings'), onClose }: {
    m: string; page?: string; label: string; findings: Finding[]; tests: PageTest[];
    tab?: 'findings' | 'tests'; onClose: () => void;
  } = $props();
  let reveal = $state(false);
  $effect(() => { page; reveal = false; });
  const isInterp = (f: Finding) => f.data.tags.some((t) => INTERPRETATION_TAGS.includes(t));
  const shown = $derived(kb.freshEyes && !reveal ? findings.filter((f) => !isInterp(f)) : findings);
  const hiddenN = $derived(findings.length - shown.length);
  const testHref = (key: string) => `#/m/${encodeURIComponent(m)}/tests/${encodeURIComponent(key)}`;
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="sheet" aria-label="Page research" onkeydown={(e) => { if (e.key === 'Escape') onClose(); }}>
  <header>
    <span class="handle" aria-hidden="true"></span>
    <div class="tabs" role="tablist">
      <button type="button" role="tab" aria-selected={tab === 'findings'} class:on={tab === 'findings'} onclick={() => (tab = 'findings')}>Findings ({findings.length})</button>
      <button type="button" role="tab" aria-selected={tab === 'tests'} class:on={tab === 'tests'} onclick={() => (tab = 'tests')}>Tests ({tests.length})</button>
    </div>
    <button type="button" class="close" aria-label="Close page research" onclick={onClose}>&times;</button>
  </header>
  <div class="scroll">
    {#if kb.enabled}
      <label class="fresh"><input type="checkbox" checked={kb.freshEyes} onchange={(e) => setFreshEyes(e.currentTarget.checked)} />
        Fresh eyes <span class="muted">(hide prior proposals and interpretations until I ask)</span></label>
      {#if page}<KnownDrawer kind="page" value={page} {label} />{/if}
    {/if}
    {#if tab === 'findings'}
      {#if findings.length === 0}<p class="muted">No research findings on {label} yet.</p>{/if}
      {#if hiddenN > 0}<p class="muted hidden-note">Fresh eyes: {hiddenN} prior proposal{hiddenN === 1 ? '' : 's'} or interpretation{hiddenN === 1 ? '' : 's'} hidden. <button type="button" class="reveal" onclick={() => (reveal = true)}>Show them</button></p>{/if}
      {#each shown as f (f.key)}<FindingCard {f} />{/each}
      <p class="muted foot">Findings come from research reports and agents. Your own notes are the round markers on the page.</p>
    {:else}
      {#if tests.length === 0}<p class="muted">No test has per-page results for {label}. See the <a href={`#/m/${encodeURIComponent(m)}/tests`}>tests dashboard</a> for whole-book results.</p>{/if}
      {#each tests as t (t.key)}
        <article class="test v-{t.result.data.verdict}">
          <h3><a href={testHref(t.key)}>{t.name}</a> <span class="verdict">{VERDICT_LABEL[t.result.data.verdict]}</span></h3>
          {#if numberRows(t.result.data).length}
            <dl>{#each numberRows(t.result.data) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>
          {/if}
          {#if t.result.data.summary}<div class="md">{@html renderMarkdown(t.result.data.summary)}</div>{/if}
        </article>
      {/each}
    {/if}
  </div>
</section>

<style>
  .sheet { display: flex; flex-direction: column; background: var(--panel); color: var(--text); min-height: 0; height: 100%; }
  header { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 12px; border-bottom: 1px solid var(--line); position: relative; }
  .handle { position: absolute; top: 4px; left: 50%; width: 40px; height: 4px; border-radius: 2px; background: var(--line); margin-left: -20px; }
  .tabs { flex: 1; display: flex; gap: 6px; margin-top: 6px; }
  .tabs button { min-height: 40px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.9rem; }
  .tabs button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  .close { width: 48px; height: 48px; font-size: 1.8rem; background: none; border: 0; color: var(--text); cursor: pointer; border-radius: 12px; }
  .scroll { overflow-y: auto; padding: 10px 12px 24px; flex: 1; display: grid; align-content: start; gap: 8px; overscroll-behavior: contain; }
  .muted { color: var(--muted); }
  .foot { font-size: 0.78rem; }
  .fresh { display: flex; gap: 8px; align-items: center; min-height: 40px; font-size: 0.88rem; }
  .fresh input { width: 20px; height: 20px; }
  .hidden-note { font-size: 0.82rem; margin: 0; }
  .reveal { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; }
  a { color: var(--focus); }
  .test { --c: #7aa7c7; border: 1px solid var(--line); border-left: 4px solid var(--c); border-radius: 10px; padding: 8px 10px; background: var(--bg); }
  .v-pass { --c: #5fd38d; } .v-fail { --c: #e0644f; } .v-mixed { --c: #c9a0ff; } .v-inconclusive { --c: var(--accent); }
  h3 { margin: 0 0 4px; font-size: 0.95rem; display: flex; gap: 8px; align-items: baseline; flex-wrap: wrap; }
  .verdict { font-size: 0.68rem; text-transform: uppercase; color: #111; background: var(--c); border-radius: 6px; padding: 2px 6px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 2px 10px; margin: 4px 0; font-size: 0.85rem; }
  dt { color: var(--muted); } dd { margin: 0; font-variant-numeric: tabular-nums; }
  .md { font-size: 0.88rem; overflow-wrap: anywhere; }
  .md :global(p) { margin: 0.4em 0; }
  .md :global(.md-table) { overflow-x: auto; }
  .md :global(td), .md :global(th) { border: 1px solid var(--line); padding: 2px 6px; }
  button:focus-visible, a:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
