<script lang="ts">
  import { api, thumbUrl } from '../lib/api';
  // A layer's smallest advertised IIIF size. info.json is read only once the thumbnail scrolls into view
  // (a page has up to 30 layers). `base` is a checked tile base (see lib/layers.ts), never a raw server string.
  let { base, alt = '' }: { base: string; alt?: string } = $props();
  let src = $state<string | null>(null);
  let failed = $state(false);
  let el: HTMLElement;

  $effect(() => {
    const b = base;
    src = null; failed = false;
    const io = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      api.info(b).then((i) => { src = thumbUrl(b, i); if (!src) failed = true; }, () => (failed = true));
    }, { rootMargin: '300px' });
    io.observe(el);
    return () => io.disconnect();
  });
</script>

<span class="thumb" class:failed bind:this={el}>
  {#if src}<img {src} {alt} loading="lazy" decoding="async" onerror={() => (failed = true)} />{/if}
</span>

<style>
  .thumb { display: block; width: 100%; height: 100%; background: var(--bg); border-radius: 6px; overflow: hidden; }
  .thumb.failed { background: repeating-linear-gradient(45deg, var(--panel-2), var(--panel-2) 6px, var(--bg) 6px, var(--bg) 12px); }
  img { width: 100%; height: 100%; object-fit: contain; display: block; }
</style>
