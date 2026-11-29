<script lang="ts">
  import type { Annotation, Region } from '../../lib/api';
  import type { AppCtx } from '../../lib/appcommands';
  import type { Nav } from '../../lib/app/nav.svelte';
  import type { Notes } from '../../lib/app/notes.svelte';
  import { pageKey, type PageState } from '../../lib/app/page.svelte';
  import type { Shelf } from '../../lib/app/shelf.svelte';
  import type { TextState } from '../../lib/app/text.svelte';
  import type { Ui } from '../../lib/app/ui.svelte';
  import { extras } from '../../lib/extras';
  import { feat } from '../../lib/featurestore.svelte';
  import { viewEnabled } from '../../lib/features';
  import type { CropBox } from '../../lib/items';
  import { showable } from '../../lib/offline';
  import { PANELS } from '../../lib/panels';
  import { preview } from '../../lib/stamp';
  import { vt } from '../../lib/viewtools.svelte';
  import type PageViewer from '../PageViewer.svelte';
  import TagPalette from '../TagPalette.svelte';
  import TextPane from '../TextPane.svelte';
  import ViewTools from '../ViewTools.svelte';
  import Splitter from './Splitter.svelte';
  import StatusCard from './StatusCard.svelte';
  import ViewerBar from './ViewerBar.svelte';

  let { ctx, nav, page, notes, shelf, text, ui, textShare = $bindable(0.5), onSizes, focus, viewer = $bindable(), onCropDone, onOpenChat, onGoItemPage }: {
    ctx: AppCtx; nav: Nav; page: PageState; notes: Notes; shelf: Shelf; text: TextState; ui: Ui;
    textShare: number; onSizes: () => void; focus: { region: Region | null; nonce: number } | null; viewer?: PageViewer;
    onCropDone: (box: { x: number; y: number; w: number; h: number } | null) => void; onOpenChat: () => void;
    onGoItemPage: (page: string, box?: CropBox | null) => void;
  } = $props();

  const m = $derived(nav.route.m ?? '');
  const p = $derived(nav.route.p);
  const detail = $derived(p && showable(page.load, pageKey(m, p)) ? page.detail : null);
  const markers = $derived(page.annotations.filter((a) => a.region && a.parent === null && a.status !== 'deleted'));
  const popup = $derived(markers.find((a) => a.id === notes.popupId) ?? null);
  // Findings pinned to a spot show as markers too (negative ids); an extra may keep some out of view (see `hideFinding`).
  const findingMarkers = $derived(page.pageFindings.filter((f) => !extras.hideFinding(f) && f.data.region).map((f, i): Annotation => ({
    id: -(i + 1), author: f.author, created_ms: f.ts_ms, updated_ms: f.ts_ms, status: null, manuscript: m,
    page: f.page ?? '', region: f.data.region, kind: 'finding', body: f.data.title, tags: f.data.tags, parent: null,
  })));
  const sideBySide = $derived(!!detail && (text.shownMode === 'side' || text.unboxedOnly));
  let stageW = $state(0);
  // The deep-zoom viewer (and OpenSeadragon) is its own chunk: the shell paints before it arrives.
  const viewerModule = import('../PageViewer.svelte');
  const pageLabel = $derived(nav.pages[nav.idx]?.label ?? p ?? '');
  // A page crop that opens in a view (offered only when that view is in this build and turned on).
  const pageCrop = $derived(extras.pageCrop && viewEnabled(feat.f, extras.pageCrop.view) ? extras.pageCrop : null);
  function pickLine(n: string) {
    text.highlight = n;
    const box = text.layer?.lines.find((l) => l.n === n)?.box;
    if (box) viewer?.flyToBox(box);
  }
</script>

<div class="pstage">
  {#if detail}<ViewerBar {ctx} />{/if}
  <div class="area" class:split={sideBySide} bind:clientWidth={stageW} style:--text-share={textShare}>
    {#if notes.stamp}
      <div class="stampbar" role="status">
        <span class="what">{notes.stamp.keep ? 'Stamping' : notes.stamp.instant || notes.stamp.template ? 'Tag' : 'Copy'}: <b>“{preview(notes.stamp.body)}”</b>{notes.stamp.keep ? ` · ${notes.stamp.placed} placed` : ''}<br />
          <small>{notes.stamp.template ? 'Tap the spot; a short form asks for the details.' : notes.stamp.keep ? 'Every tap on the page drops this note.' : notes.stamp.instant ? 'Tap the spot to place it.' : 'Tap the spot for the copy; you can edit it before saving.'}</small></span>
        {#if !notes.stamp.keep}<button type="button" class="ws-btn" onclick={() => (notes.stamp = notes.stamp && { ...notes.stamp, keep: true })}>Keep placing</button>{/if}
        <button type="button" class="ws-btn primary" onclick={() => notes.endStamp()}>{notes.stamp.keep ? 'Done' : 'Cancel'}</button>
      </div>
    {/if}
    {#if detail && text.mode === 'overlay' && text.layer && !text.hasBoxes}
      <p class="nopos" role="status">No line positions on this page yet, so the text is shown beside the image.</p>
    {/if}
    <div class="viewer-slot">
      {#if detail}
        {#await viewerModule}<StatusCard icon="image" title={`Opening ${pageLabel}`} busy />{:then { default: PV }}
        {#key `${detail.manuscript}/${detail.page}/${detail.image.sha256}`}
          <PV bind:this={viewer} {detail} annotations={[...markers, ...findingMarkers]} selectedId={notes.selectedId} {focus} onSelect={(id) => notes.select(id)} onLongPress={(pt) => notes.startNew(pt)}
                      textLayer={text.layer} overlay={text.shownMode === 'overlay'} opacity={text.opacity} highlight={text.highlight} onLine={pickLine} fontFamily={text.family} fontCov={text.cov} fontBorrowed={text.borrowed}
                      placing={notes.placing} onPlace={(pt) => notes.place(pt)} {popup} canEdit={!!popup && popup.author === notes.me}
                      onPopupClose={() => (notes.popupId = null)} onOpenThread={(id) => notes.openThread(id)} onEdit={(id, b) => notes.editNote(id, b)} onDelete={(id) => notes.deleteNote(id)}
                      onCopy={(a) => notes.copyNote(a)} quietPlacing={!!notes.stamp} palette={notes.palette} onPreset={(a) => notes.presetFrom(a)} onDropTag={(t, tpl, pt) => notes.dropTag(t, tpl, pt)}
                      cropping={ui.cropping} {onCropDone}
                      bind:itemCropping={ui.itemCropping} pageItems={shelf.pageItems} allItems={shelf.items} allLinks={shelf.links} pages={nav.pages}
                      selectedItemKey={shelf.selectedKey} onSelectItem={(k) => { shelf.selectedKey = k; if (k) notes.popupId = null; }}
                      onSaveItem={shelf.save} onUpdateItem={shelf.update} onCreateLink={shelf.link} onDeleteLink={shelf.unlink}
                      onGoPage={onGoItemPage} onCompare={(a, b) => shelf.openCompare(a, b)}
                      overlays={page.overlayMetas} overlayPrefs={page.overlayPrefs} onOverlayInfo={(l, i) => (page.overlayInfo[l] = i)} onMarkWrong={(a) => page.markOverlayWrong(a)}
                      {onOpenChat} cropHint={pageCrop?.hint ?? null} />
        {/key}
        {:catch}<StatusCard icon="wifi-slash" title="The page viewer could not be loaded" body="Check the connection and reload." action="Reload" onAction={() => location.reload()} />
        {/await}
      {:else if page.load.s === 'offline'}
        <StatusCard icon="wifi-slash" title={`${pageLabel} is not saved on this device`} body="You are offline. Pages you have opened before still work; this one opens when the connection is back." action="Try again" onAction={() => page.retry()} />
      {:else if page.load.s === 'error'}
        <StatusCard icon="warning-circle" title={`${pageLabel} could not be opened`} body={page.load.message} action="Try again" onAction={() => page.retry()} />
      {:else if p}
        <StatusCard icon="image" title={`Opening ${pageLabel}`} busy />
      {/if}
    </div>
    {#if sideBySide}
      <Splitter spec={PANELS.text} bind:value={textShare} dir={-1} scale={Math.max(1, stageW)} label="Resize the text beside the page" onDone={onSizes} />
      <div class="text-slot"><TextPane layer={text.layer} highlight={text.highlight} fontFamily={text.family} fontLabel={text.fontLabel} fontCov={text.cov} fontBorrowed={text.borrowed} fontOptions={text.alphaLayer ? [] : text.options} bind:fontChoice={text.choice} alphabets={text.alphaLayers} bind:alphabet={text.alphabet} onLine={pickLine} onlyUnboxed={text.unboxedOnly} /></div>
    {/if}
    {#if ui.tagsOpen && notes.palette}
      <div class="palette-slot">
        <TagPalette palette={notes.palette} bind:keep={notes.paletteKeep} armed={notes.stamp?.body ?? null} onPick={(t, tpl) => notes.pickTag(t, tpl)} onSave={(pl) => notes.savePalette(pl)} onClose={() => (ui.tagsOpen = false)} />
      </div>
    {/if}
    {#if ui.textToolsOpen && detail}
      <div class="tools-slot">
        <ViewTools layers={text.baseLayers} alphabets={text.alphaLayers} bind:alphabet={text.alphabet} overlayPages={text.overlayPages} {m}
                   cropLabel={pageCrop?.label} onCrop={pageCrop ? () => { ui.textToolsOpen = false; ui.cropping = true; ui.itemCropping = false; notes.placing = false; } : null}
                   onCropItem={() => { ui.textToolsOpen = false; ui.itemCropping = true; ui.cropping = false; notes.placing = false; }}
                   onPick={(pg) => { ui.textToolsOpen = false; nav.go({ m, p: pg }); }}
                   overlays={page.overlayMetas} overlayPrefs={page.overlayPrefs} overlayInfo={page.overlayInfo} onOverlayPref={(l, pr) => page.setOverlayPref(l, pr)}
                   fontOptions={text.alphaLayer ? [] : text.options} fontLabel={text.fontLabel} bind:fontChoice={text.choice}
                   bind:layerId={text.layerId} bind:mode={text.mode} bind:opacity={text.opacity} bind:contrast={vt.contrast} bind:mirror={vt.mirror}
                   onClose={() => (ui.textToolsOpen = false)} />
      </div>
    {/if}
  </div>
</div>

<style>
  .pstage { position: absolute; inset: 0; display: flex; flex-direction: column; }
  .area { position: relative; order: 1; flex: 1; min-height: 0; display: flex; }
  .viewer-slot { position: relative; flex: 1; min-width: 0; min-height: 0; background: var(--ws-color-sunken); }
  .text-slot { min-height: 0; min-width: 0; border-left: 1px solid var(--ws-color-border); background: var(--ws-color-surface); }
  /* Side by side the panel docks over the image, beside the text, so both stay usable. */
  .area.split .tools-slot { right: calc(var(--text-share) * 100% + var(--ws-space-2)); max-width: calc((1 - var(--text-share)) * 100% - 16px); }
  .area.split .viewer-slot { flex: 0 0 calc((1 - var(--text-share)) * 100%); }
  .area.split .text-slot { flex: 1; }
  .stampbar { position: absolute; z-index: 6; left: var(--ws-space-2); right: var(--ws-space-2); top: var(--ws-space-2); display: flex; gap: var(--ws-space-2); align-items: center; flex-wrap: wrap;
              background: var(--ws-color-overlay); color: var(--ws-color-text); border: 1px solid var(--ws-color-accent); border-radius: var(--ws-radius-lg); padding: var(--ws-space-2) var(--ws-space-3); box-shadow: var(--ws-elevation-2); }
  .stampbar .what { flex: 1 1 160px; overflow-wrap: anywhere; }
  .stampbar small { color: var(--ws-color-text-muted); }
  .nopos { position: absolute; z-index: 4; left: 50%; top: var(--ws-space-2); transform: translateX(-50%); margin: 0; width: min(92%, 520px); box-sizing: border-box;
           background: var(--ws-color-overlay); color: var(--ws-color-text); border: 1px solid var(--ws-color-border); padding: var(--ws-space-2) var(--ws-space-3); border-radius: var(--ws-radius-lg); font-size: var(--ws-type-label-size); text-align: center; box-shadow: var(--ws-elevation-2); }
  .palette-slot { position: fixed; z-index: 12; left: 0; right: 0; bottom: 0; height: 55dvh; display: flex; }
  .palette-slot :global(.pal) { flex: 1; border-radius: var(--ws-radius-xl) var(--ws-radius-xl) 0 0; }
  .tools-slot { position: absolute; z-index: 14; right: var(--ws-space-2); top: var(--ws-space-2); max-width: calc(100vw - 16px); max-height: calc(100% - 16px); overflow-y: auto; overscroll-behavior: contain; border-radius: var(--ws-radius-xl); }
  @media (max-width: 899px) {
    .pstage { flex-direction: column; }
    .area.split { flex-direction: column; }
    .area.split .viewer-slot { flex: 1 1 50%; }
    .area.split .text-slot { flex: 1 1 50%; border-left: 0; border-top: 1px solid var(--ws-color-border); }
    .area.split :global(.split) { display: none; }
    .area.split .tools-slot { right: var(--ws-space-2); max-width: calc(100vw - 16px); max-height: calc(50% - 16px); }
  }
  @media (min-width: 900px) {
    .palette-slot { position: absolute; z-index: 5; left: var(--ws-space-2); right: auto; top: var(--ws-space-2); bottom: var(--ws-space-2); height: auto; width: clamp(240px, 24vw, 340px); }
    .palette-slot :global(.pal) { border-radius: var(--ws-radius-xl); }
  }
</style>
