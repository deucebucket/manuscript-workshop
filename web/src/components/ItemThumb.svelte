<script lang="ts">
  import { api } from '../lib/api';
  import { itemCssFilter, itemCssTransform, type SavedItemRec } from '../lib/items';

  let { m, item, size = 72, highRes = false }: {
    m: string;
    item: SavedItemRec;
    size?: number;
    highRes?: boolean;
  } = $props();

  let iiifImg = $state<{ url: string; w: number; h: number } | null>(null);

  const cssTf = $derived(itemCssTransform(item.data.transform));
  const cssFl = $derived(itemCssFilter(item.data.transform));
  const needIiif = $derived(highRes || !item.data.thumbnail);

  $effect(() => {
    const page = item.data.page;
    if (!needIiif || !m || !page) { iiifImg = null; return; }
    let live = true;
    const base = `/iiif/${encodeURIComponent(m)}/${encodeURIComponent(page)}`;
    api.info(base).then((info) => {
      if (!live) return;
      const sizes = [...(info.sizes ?? [])].sort((a, b) => a.width - b.width);
      // Pick crisp size (~1400-2200px for highRes, ~600px for thumb fallback)
      const want = highRes ? 1600 : 600;
      const chosen = sizes.find((s) => s.width >= want) ?? sizes[sizes.length - 1];
      if (!chosen) return;
      iiifImg = { url: `${base}/full/${chosen.width},/0/default.jpg`, w: chosen.width, h: chosen.height };
    }).catch(() => {});
    return () => { live = false; };
  });

  const vb = $derived.by(() => {
    if (!iiifImg) return null;
    const b = item.data.box;
    return `${(b.x * iiifImg.w).toFixed(1)} ${(b.y * iiifImg.h).toFixed(1)} ${(b.w * iiifImg.w).toFixed(1)} ${(b.h * iiifImg.h).toFixed(1)}`;
  });
</script>

<div class="ithumb" class:high={highRes} style:--sz={`${size}px`}>
  {#if highRes && iiifImg && vb}
    <svg class="media" viewBox={vb} style:transform={cssTf} style:filter={cssFl} role="img" aria-label={item.data.title}>
      <image href={iiifImg.url} width={iiifImg.w} height={iiifImg.h} />
    </svg>
  {:else if item.data.thumbnail}
    <img class="media" src={item.data.thumbnail} alt={item.data.title} style:transform={cssTf} style:filter={cssFl} draggable="false" />
  {:else if iiifImg && vb}
    <svg class="media" viewBox={vb} style:transform={cssTf} style:filter={cssFl} role="img" aria-label={item.data.title}>
      <image href={iiifImg.url} width={iiifImg.w} height={iiifImg.h} />
    </svg>
  {:else}
    <span class="ph">{item.data.page}</span>
  {/if}
</div>

<style>
  .ithumb {
    width: var(--sz); height: var(--sz); flex: none;
    border-radius: 8px; border: 1px solid var(--line); background: #14100c;
    overflow: hidden; display: grid; place-items: center; position: relative;
  }
  .ithumb.high {
    width: 100%; height: 100%; border-radius: 0; border: 0; background: #0c0a08;
  }
  .media {
    width: 100%; height: 100%; object-fit: contain; display: block;
    transition: transform 0.14s ease-out;
  }
  .ph { font-size: 0.72rem; color: var(--muted); }
</style>
