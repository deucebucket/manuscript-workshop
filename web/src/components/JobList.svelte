<script lang="ts">
  import { isFinished, jobLabel, percent, visibleJobs, type JobView } from '../lib/importer';
  import { dismissJob, importState } from '../lib/importjobs.svelte';
  import { api } from '../lib/api';

  let { onOpen }: { onOpen: (slug: string) => void } = $props();
  const jobs = $derived(visibleJobs(importState.jobs, new Set(importState.dismissed)));
  const cancel = (j: JobView) => api.importCancel(j.id).catch(() => {});
</script>

{#if jobs.length}
  <ul class="jobs" aria-label="Imports">
    {#each jobs as j (j.id)}
      {@const pct = percent(j)}
      <li class={j.state}>
        <div class="row">
          <strong>{j.title}</strong>
          {#if isFinished(j)}
            {#if j.state === 'done'}<button type="button" onclick={() => onOpen(j.slug)}>Open</button>{/if}
            <button type="button" class="x" aria-label={`Dismiss ${j.title}`} onclick={() => dismissJob(j.id)}>&times;</button>
          {:else}
            <button type="button" onclick={() => cancel(j)}>Cancel</button>
          {/if}
        </div>
        {#if !isFinished(j) || j.state === 'done'}
          <progress max="100" value={pct ?? undefined} aria-label={`${j.title}: ${jobLabel(j)}`}></progress>
        {/if}
        <small role={j.state === 'failed' ? 'alert' : undefined}>{jobLabel(j)}</small>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .jobs { list-style: none; margin: 0 0 12px; padding: 0 0 12px; display: grid; gap: 8px; border-bottom: 1px solid var(--line); }
  li { display: grid; gap: 4px; padding: 8px 10px; border-radius: 10px; background: var(--bg); border: 1px solid var(--line); }
  li.failed { border-color: #a5472d; }
  .row { display: flex; align-items: center; gap: 8px; }
  strong { flex: 1; min-width: 0; overflow-wrap: anywhere; font-size: 0.9rem; }
  small { color: var(--muted); overflow-wrap: anywhere; }
  progress { width: 100%; height: 10px; accent-color: var(--accent); }
  button { min-height: 44px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.85rem; font-weight: 600; cursor: pointer; }
  .x { min-width: 44px; font-size: 1.3rem; padding: 0; }
  button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
