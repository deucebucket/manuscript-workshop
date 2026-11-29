<script lang="ts">
  import { api, thumbUrl } from '../lib/api';
  let { tilesUrl, alt = '' }: { tilesUrl: string; alt?: string } = $props();
  let src = $state<string | null>(null);
  let el: HTMLElement;

  // Read info.json only once the row scrolls into view: a library has hundreds of pages.
  $effect(() => {
    const io = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      api.info(tilesUrl).then((i) => (src = thumbUrl(tilesUrl, i)), () => {});
    }, { rootMargin: '200px' });
    io.observe(el);
    return () => io.disconnect();
  });
</script>

<span class="thumb" bind:this={el}>
  {#if src}<img {src} {alt} loading="lazy" decoding="async" />{/if}
</span>

<style>
  .thumb { display: block; width: 64px; height: 44px; flex: none; background: var(--bg); border-radius: 6px; overflow: hidden; }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
</style>
