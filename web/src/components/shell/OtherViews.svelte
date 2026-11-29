<script lang="ts">
  import { encodeCompareTarget } from '../../lib/items';
  import type { Nav } from '../../lib/app/nav.svelte';
  import type { PageState } from '../../lib/app/page.svelte';
  import type { Shelf } from '../../lib/app/shelf.svelte';
  import type { CropBox } from '../../lib/items';
  import StatusCard from './StatusCard.svelte';
  import { extraView, type ViewProps } from '../../lib/extras';

  // Every view other than the page. Each is its own chunk, fetched the first time it is opened.
  let { nav, page, shelf, onAskChat, onAskEquation, onOpenBox, onGoItemPage }: {
    nav: Nav; page: PageState; shelf: Shelf;
    onAskChat: (k: string | null) => void; onAskEquation: (k: string | null) => void;
    onOpenBox: (page: string, b: [number, number, number, number]) => void;
    onGoItemPage: (page: string, box?: CropBox | null) => void;
  } = $props();
  const r = $derived(nav.route);
  const m = $derived(r.m ?? '');
  const go: Nav['go'] = (x) => nav.go(x);
  const openPage = (p: string) => go({ m, p });
  // A view an extra adds (see lib/extras.ts), with the common props it picks from.
  const extra = $derived(extraView(r.view));
  const common = $derived<ViewProps>({
    m, sub: r.t, pages: nav.pages, openPage, openBox: onOpenBox,
    route: (t) => go({ m, view: r.view, t }), askChat: onAskChat, askEquation: onAskEquation,
  });
</script>

{#snippet loading()}<StatusCard icon="book-open" title="Opening…" busy />{/snippet}
{#snippet failed()}<StatusCard icon="wifi-slash" title="This view could not be loaded" body="Check the connection and try again." action="Reload" onAction={() => location.reload()} />{/snippet}

{#if extra}
  {#await extra.load()}{@render loading()}{:then { default: V }}{#key r.view}<V {...extra.props(common)} />{/key}{:catch}{@render failed()}{/await}
{:else if r.view === 'research'}
  {#await import('../ResearchView.svelte')}{@render loading()}{:then { default: V }}<V {m} findings={page.allFindings} loading={page.allLoading} />{:catch}{@render failed()}{/await}
{:else if r.view === 'filters' && r.p}
  {#await import('../FiltersView.svelte')}{@render loading()}{:then { default: V }}
    {#key `${m}/${r.p}`}<V {m} p={r.p} l={r.l ?? null} c={r.c ?? null} onRoute={(l: string | null, c: string | null) => nav.replace({ m, p: r.p, view: 'filters', l, c })} />{/key}
  {:catch}{@render failed()}{/await}
{:else if r.view === 'explore'}
  {#await import('../../lib/explore/Explore.svelte')}{@render loading()}{:then { default: V }}<V {m} sub={r.t} />{:catch}{@render failed()}{/await}
{:else if r.view === 'tests'}
  {#await import('../TestsView.svelte')}{@render loading()}{:then { default: V }}
    <V {m} manuscript={nav.current} t={r.t} findingsCount={page.allFindings.length} pagesCount={nav.pages.length} />
  {:catch}{@render failed()}{/await}
{:else if r.view === 'compare'}
  {#await import('../CompareView.svelte')}{@render loading()}{:then { default: V }}
    <V {m} pages={nav.pages} items={shelf.items} links={shelf.links} targetA={shelf.targetA} targetB={shelf.targetB}
       onChangeTargets={(a, b) => go({ m, view: 'compare', a: encodeCompareTarget(a), b: encodeCompareTarget(b) })}
       onUpdateItem={shelf.update} onOpenPage={onGoItemPage} />
  {:catch}{@render failed()}{/await}
{/if}
