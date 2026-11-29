<script lang="ts">
  import type { Chart } from '../lib/api';
  let { chart }: { chart: Chart } = $props();
  const max = $derived(Math.max(...chart.values.map(Math.abs), 1e-9));
  const fmt = (v: number) => String(Number(v.toPrecision(3)));
</script>

<figure>
  {#if chart.title}<figcaption>{chart.title}</figcaption>{/if}
  <div class="rows" role="img" aria-label={`${chart.title}: ${chart.labels.map((l, i) => `${l} ${fmt(chart.values[i])}`).join(', ')}`}>
    {#each chart.labels as l, i}
      <span class="l">{l}</span>
      <span class="track"><span class="bar" class:neg={chart.values[i] < 0} style:width={`${(Math.abs(chart.values[i]) / max) * 100}%`}></span></span>
      <span class="v">{fmt(chart.values[i])}</span>
    {/each}
  </div>
</figure>

<style>
  figure { margin: 8px 0; }
  figcaption { font-size: 0.8rem; color: var(--muted); margin-bottom: 4px; }
  .rows { display: grid; grid-template-columns: minmax(60px, max-content) 1fr auto; gap: 4px 8px; align-items: center; font-size: 0.8rem; }
  .l { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 180px; }
  .track { height: 12px; background: var(--panel-2); border-radius: 3px; overflow: hidden; }
  .bar { display: block; height: 100%; background: var(--accent); }
  .bar.neg { background: #7aa7c7; }
  .v { font-variant-numeric: tabular-nums; }
</style>
