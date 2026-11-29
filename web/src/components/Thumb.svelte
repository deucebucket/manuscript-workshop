<script lang="ts">
  import { api, thumbUrl } from '../lib/api';
  // `src`: a versioned thumbnail URL from the page list (preferred). Without one, the smallest size the
  // page's tiles advertise, read once the row scrolls into view (a library has hundreds of pages).
  // `tilesUrl` is tried first (the versioned, cache-forever address), then `fallbackUrl`.
  let { tilesUrl, fallbackUrl = null, src: given = null, alt = '' }: { tilesUrl: string; fallbackUrl?: string | null; src?: string | null; alt?: string } = $props();
  let found = $state<string | null>(null);
  let el: HTMLElement;
  const src = $derived(given ?? found);

  $effect(() => {
    if (given) return;
    const io = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      api.info(tilesUrl).then((i) => (found = thumbUrl(tilesUrl, i)), () => {
        if (fallbackUrl) api.info(fallbackUrl).then((i) => (found = thumbUrl(fallbackUrl, i)), () => {});
      });
    }, { rootMargin: '200px' });
    io.observe(el);
    return () => io.disconnect();
  });
</script>

<span class="thumb" bind:this={el}>
  {#if src}<img {src} {alt} loading="lazy" decoding="async" />{/if}
</span>

<style>
  .thumb { display: block; width: 40px; height: 52px; flex: none; background: var(--ws-color-sunken); border-radius: var(--ws-radius-sm); overflow: hidden; border: 1px solid var(--ws-color-border); }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
</style>
