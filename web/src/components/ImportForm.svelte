<script lang="ts">
  import { attributionLine, editsFromForm, formFromPlan, licenceLine, startBlocker, type PlanViewDto } from '../lib/importer';

  let { plan, busy = false, onStart, onOpenExisting, onPickEntry, onBack }: {
    plan: PlanViewDto; busy?: boolean;
    onStart: (edits: Record<string, string | boolean>) => void;
    onOpenExisting: (slug: string) => void;
    onPickEntry: (manifestUrl: string) => void;
    onBack: () => void;
  } = $props();

  // The parent re-creates this component for each new plan (keyed by plan id), so the first value is the right one.
  // svelte-ignore state_referenced_locally
  let form = $state(formFromPlan(plan));
  const blocker = $derived(startBlocker(form, plan));
  const m = $derived(plan.metadata);
</script>

{#if plan.kind === 'iiif_collection' || plan.kind === 'catalogue'}
  <p>This lists {plan.collection_entries.length} manuscript{plan.collection_entries.length === 1 ? '' : 's'}. Choose one.</p>
  <ul class="entries">
    {#each plan.collection_entries as en}
      <li><button type="button" onclick={() => onPickEntry(en.manifest_url)}>{en.label}</button></li>
    {/each}
  </ul>
{:else}
  <form onsubmit={(e) => { e.preventDefault(); if (!blocker) onStart(editsFromForm(form, plan)); }}>
    <div class="grid">
      <label>Title<input bind:value={form.title} /></label>
      <label>Shelfmark<input bind:value={form.shelfmark} /></label>
      <label>Institution<input bind:value={form.institution} /></label>
      <label>Date<input bind:value={form.date} /></label>
    </div>
    <dl class="rights" aria-label="Licence and attribution (from the source, always kept)">
      <dt>Licence</dt><dd data-test="licence">{licenceLine(m)}</dd>
      <dt>Attribution</dt><dd data-test="attribution">{attributionLine(m)}</dd>
      {#if m.source_url}<dt>Source</dt><dd class="url">{m.source_url}</dd>{/if}
    </dl>
    <p class="count"><strong>{plan.page_count}</strong> page{plan.page_count === 1 ? '' : 's'}</p>
    {#if plan.pages.some((p) => p.thumb)}
      <div class="thumbs" aria-label="First pages">
        {#each plan.pages.filter((p) => p.thumb).slice(0, 8) as p}
          <figure><img src={p.thumb} alt={`Page ${p.label}`} loading="lazy" referrerpolicy="no-referrer" /><figcaption>{p.label}</figcaption></figure>
        {/each}
      </div>
    {:else if plan.pages.length}
      <p class="labels">{plan.pages.slice(0, 6).map((p) => p.label).join(', ')}{plan.page_count > 6 ? ', ...' : ''}</p>
    {/if}
    {#each plan.warnings as w}<p class="warn">{w}</p>{/each}
    {#if plan.duplicate_of}
      <div class="dup" role="alert">
        <p>This looks like <strong>{plan.duplicate_of}</strong>, which is already in the library.</p>
        <button type="button" onclick={() => onOpenExisting(plan.duplicate_of!)}>Open existing</button>
        <label class="anyway"><input type="checkbox" bind:checked={form.allowDuplicate} /> Import anyway</label>
      </div>
    {/if}
    <div class="actions">
      <button type="button" onclick={onBack}>Back</button>
      <button type="submit" class="go" disabled={busy || !!blocker} title={blocker ?? ''}>Start</button>
    </div>
    {#if blocker && !plan.duplicate_of}<p class="warn">{blocker}</p>{/if}
  </form>
{/if}

<style>
  form { display: grid; gap: 12px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 10px; }
  label { display: grid; gap: 4px; font-size: 0.85rem; color: var(--muted); }
  input:not([type='checkbox']) { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; min-height: 48px; padding: 0 10px; box-sizing: border-box; width: 100%; }
  .rights { display: grid; grid-template-columns: auto 1fr; gap: 4px 12px; margin: 0; padding: 10px 12px; border-radius: 10px; background: var(--bg); border: 1px solid var(--line); }
  .rights dt { color: var(--muted); font-size: 0.85rem; }
  .rights dd { margin: 0; overflow-wrap: anywhere; }
  .url { font-size: 0.8rem; color: var(--muted); }
  .count { margin: 0; }
  .thumbs { display: flex; gap: 8px; overflow-x: auto; padding-bottom: 4px; }
  figure { margin: 0; flex: none; text-align: center; font-size: 0.75rem; color: var(--muted); }
  img { height: 84px; width: auto; border-radius: 6px; background: var(--bg); display: block; }
  .labels { margin: 0; color: var(--muted); }
  .warn { margin: 0; padding: 6px 10px; border-radius: 8px; background: #3a2c0f; color: #f3d9a0; font-size: 0.9rem; }
  .dup { display: flex; flex-wrap: wrap; gap: 8px 12px; align-items: center; padding: 10px 12px; border-radius: 10px; background: #3a2c0f; color: #f3d9a0; }
  .dup p { margin: 0; flex: 1 1 100%; }
  .anyway { display: flex; align-items: center; gap: 6px; color: inherit; font-size: 0.95rem; min-height: 48px; }
  .actions { display: flex; gap: 8px; justify-content: flex-end; }
  button { min-height: 48px; padding: 0 18px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-weight: 600; cursor: pointer; }
  .go { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  button:disabled { opacity: 0.5; cursor: default; }
  .entries { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; max-height: 40dvh; overflow-y: auto; }
  .entries button { width: 100%; text-align: left; }
  button:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
