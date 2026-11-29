<script lang="ts">
  /** "Check my idea": plain words in; out come cited passages: was it tested, what it must fit,
   * prior research, and what a fair test needs. A model summary appears only when generation
   * through the configured model is available, and is labelled as such. */
  import { kbApi, type KbIdea, type KbItem as Item } from '../lib/kb';
  import { kb } from '../lib/kb.svelte';
  import KbItem from './KbItem.svelte';
  import { autogrow } from '../lib/autogrow';

  let text = $state('');
  let res = $state<KbIdea | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let reveal = $state(false);

  async function check() {
    const t = text.trim();
    if (!t || busy) return;
    busy = true; error = null; res = null; reveal = false;
    try { res = await kbApi.idea(t); } catch (e) { error = e instanceof Error ? e.message : String(e); } finally { busy = false; }
  }
  const hidePrior = $derived(kb.freshEyes && !reveal);
  const sections = $derived<{ title: string; items: Item[]; empty: string; interp?: boolean }[]>(res ? [
    { title: 'Has it (or something close) been tested?', items: res.tested, empty: 'No test in the record matches this closely.' },
    { title: 'Registered hypotheses like it (with their verdict status)', items: res.contenders, empty: 'No registered hypothesis matches closely.' },
    { title: 'Constraints it must fit (certified first)', items: res.constraints, empty: 'No constraint matches closely.' },
    { title: 'Prior research (proposals, not findings)', items: res.prior_research, empty: 'No prior research matches closely.', interp: true },
    { title: 'Owner ideas on file', items: res.owner_ideas, empty: 'No owner idea on file matches.', interp: true },
  ] : []);
</script>

{#if kb.enabled}
  <section class="idea" aria-label="Check my idea">
    <form onsubmit={(e) => { e.preventDefault(); check(); }}>
      <label for="idea-text" class="lbl">Check my idea</label>
      <textarea id="idea-text" bind:value={text} rows="2" maxlength="1000" use:autogrow={200}
                placeholder="Say it in plain words, e.g. 'the word daiin works like a full stop'"
                onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); check(); } }}></textarea>
      <button type="submit" disabled={busy || !text.trim()}>{busy ? 'Checking…' : 'Check'}</button>
    </form>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if res}
      <div class="out" aria-live="polite">
        {#if res.bridged?.length}
          <p class="bridged">Also searched under the project's words:
            {#each res.bridged as b, i}{i ? '; ' : ' '}<span title={b.source}>{b.phrase} &rarr; <strong>{b.terms.join(', ')}</strong></span>{/each}</p>
        {/if}
        {#if res.nothing_found}<p class="none">Nothing found: the record has nothing close to this idea. That can mean it is new; it is not evidence either way.</p>{/if}
        {#if res.summary && res.summary.text}
          <div class="summary">
            <p class="slabel">{res.summary.label}. Speculation is not included; every sentence points to a passage below.</p>
            <p>{res.summary.text}</p>
          </div>
        {:else if !res.nothing_found}
          <p class="muted small">No summary: {res.generation.reason}. These are the closest passages, ranked.</p>
        {/if}
        {#each sections as s}
          <h4>{s.title}</h4>
          {#if s.interp && hidePrior && s.items.length}
            <p class="fresh">Fresh eyes is on: {s.items.length} hidden. <button type="button" onclick={() => (reveal = true)}>Show</button></p>
          {:else if s.items.length}
            <ul>{#each s.items as it (it.cite)}<KbItem {it} />{/each}</ul>
          {:else}
            <p class="muted small">{s.empty}</p>
          {/if}
        {/each}
        {#if res.weak_matches?.length}
          <details class="weak">
            <summary>Weak matches ({res.weak_matches.length}): did not pass the relevance check, may not be about this idea</summary>
            <ul>{#each res.weak_matches as it (it.cite)}<KbItem {it} />{/each}</ul>
          </details>
        {/if}
        <h4>What a fair test would need</h4>
        <ul class="rules">
          {#each res.fair_test.rules as r}<li><span>{r.text.replace(/\*\*/g, '')}</span> <code>{r.cite}</code></li>{/each}
        </ul>
        {#if res.fair_test.registry_controls.length}
          <p class="muted small">Controls already written for the closest registered hypotheses:</p>
          <ul>{#each res.fair_test.registry_controls as it (it.cite)}<KbItem {it} />{/each}</ul>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .idea { display: grid; gap: 8px; min-width: 0; }
  form { display: grid; grid-template-columns: 1fr auto; gap: 6px; align-items: end; }
  .lbl { grid-column: 1 / -1; font-weight: 700; }
  textarea { width: 100%; box-sizing: border-box; min-height: 44px; resize: none; border-radius: 10px; border: 1px solid var(--line); background: var(--bg); color: var(--text); padding: 8px 10px; font: inherit; }
  button { min-height: 44px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--accent); background: var(--accent); color: var(--on-accent); font: inherit; font-weight: 700; cursor: pointer; }
  button:disabled { opacity: 0.5; cursor: default; }
  .fresh button { min-height: 36px; background: var(--panel); color: var(--text); border-color: var(--line); font-weight: 400; }
  .out { display: grid; gap: 6px; }
  h4 { margin: 8px 0 0; font-size: 0.88rem; }
  ul { margin: 0; padding: 0; display: grid; gap: 6px; }
  .rules { padding-left: 0; }
  .rules li { list-style: none; font-size: 0.82rem; border-left: 3px solid var(--line); padding: 2px 8px; overflow-wrap: anywhere; }
  .rules code { font-size: 0.72rem; color: var(--muted); }
  .summary { border: 1px solid var(--accent); border-radius: 10px; padding: 8px 10px; }
  .summary p { margin: 0.3em 0; }
  .slabel { font-size: 0.74rem; color: var(--muted); }
  .none { border: 1px dashed var(--line); border-radius: 10px; padding: 8px 10px; margin: 0; }
  .fresh { margin: 0; font-size: 0.85rem; }
  .small { font-size: 0.8rem; margin: 0; }
  .muted { color: var(--muted); }
  .error { color: #e0644f; }
  .bridged { margin: 0; font-size: 0.82rem; color: var(--muted); overflow-wrap: anywhere; }
  .bridged strong { color: var(--text); font-weight: 600; }
  .weak { border: 1px dashed var(--line); border-radius: 10px; padding: 6px 8px; }
  .weak summary { min-height: 40px; display: flex; align-items: center; cursor: pointer; font-size: 0.85rem; color: var(--muted); }
  .weak ul { margin-top: 6px; }
</style>
