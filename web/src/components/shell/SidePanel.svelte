<script lang="ts">
  import type { Nav } from '../../lib/app/nav.svelte';
  import type { Notes } from '../../lib/app/notes.svelte';
  import type { PageState } from '../../lib/app/page.svelte';
  import type { Shelf } from '../../lib/app/shelf.svelte';
  import type { Ui } from '../../lib/app/ui.svelte';
  import { isCounted, nextUncounted } from '../../lib/counts';
  import type { CropBox } from '../../lib/items';
  import CountsSheet from '../CountsSheet.svelte';
  import ItemsDrawer from '../ItemsDrawer.svelte';
  import NoteSheet from '../NoteSheet.svelte';
  import PagePanel from '../PagePanel.svelte';

  // The side panel: a note's thread (new or open), else the chosen panel (items, research, counts).
  let { nav, page, notes, shelf, ui, onGoItemPage }: {
    nav: Nav; page: PageState; notes: Notes; shelf: Shelf; ui: Ui; onGoItemPage: (page: string, box?: CropBox | null) => void;
  } = $props();
  const m = $derived(nav.route.m ?? '');
  const isPage = $derived(nav.route.view === 'page');
  const root = $derived(page.annotations.find((a) => a.id === notes.selectedId) ?? null);
  const replies = $derived(page.annotations.filter((a) => a.parent !== null && a.parent === notes.selectedId));
  const counted = $derived(page.countsExport?.pages.filter(isCounted).length ?? 0);
  const label = $derived(nav.pages[nav.idx]?.label ?? nav.route.p ?? '');
  let researchTab = $state<'findings' | 'tests'>('findings');
  function nextCounted() {
    if (!page.countsExport || !m) return;
    const n = nextUncounted(page.countsExport, nav.route.p);
    if (n) nav.go({ m, p: n });
  }
</script>

{#if isPage && notes.sheetMode}
  {#key notes.draft}<NoteSheet mode={notes.sheetMode} {root} {replies} prefill={notes.prefill} recent={notes.recent} onCopy={(a) => notes.copyNote(a)} palette={notes.palette}
     onFields={(id, f) => notes.saveFields(id, f)} onClose={() => { notes.closeSheet(); if (notes.stamp && !notes.stamp.keep) notes.endStamp(); }}
     onCreate={(a) => notes.create(a)} onReply={(id, b) => notes.reply(id, b)} onTags={(id, t) => notes.setTags(id, t)} error={notes.sheetError} />{/key}
{:else if ui.panel === 'items' && m}
  <ItemsDrawer {m} pages={nav.pages} currentPage={isPage ? nav.route.p : null} items={shelf.items} links={shelf.links} palette={notes.palette}
               onStartCrop={() => { ui.panel = null; ui.itemCropping = true; ui.cropping = false; notes.placing = false; }}
               onUpdateItem={shelf.update} onDeleteItem={shelf.remove} onCreateLink={shelf.link} onDeleteLink={shelf.unlink}
               onGoPage={onGoItemPage} onCompare={(a, b) => { ui.panel = null; shelf.openCompare(a, b); }} onClose={() => (ui.panel = null)} />
{:else if isPage && ui.panel === 'research' && m}
  <PagePanel {m} page={nav.route.p ?? ''} {label} findings={page.pageFindings} tests={page.pageTests} bind:tab={researchTab} onClose={() => (ui.panel = null)} />
{:else if isPage && ui.panel === 'counts' && page.counts}
  {#key page.counts.page}<CountsSheet {m} counts={page.counts} onFieldsChanged={() => page.refreshCounts(true)} {counted} total={page.countsExport?.pages_total ?? 0}
     onClose={() => (ui.panel = null)} onSave={(f, i) => page.saveCount(f, i)} onNext={nextCounted} error={page.countsError} />{/key}
{/if}
