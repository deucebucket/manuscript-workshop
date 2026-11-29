<script lang="ts">
  import type { TextLayer } from '../lib/api';
  import Icon from './ui/Icon.svelte';
  import { captionFor } from '../lib/fontchoice';
  import { extras } from '../lib/extras';
  import { vt } from '../lib/viewtools.svelte';
  import { feat } from '../lib/featurestore.svelte';
  import { viewEnabled } from '../lib/features';
  import { alphabetName } from '../lib/alphabet';
  import type { TextMode } from '../lib/findings';
  import type { OverlayMeta, OverlayPref } from '../lib/overlay';
  import type { OverlayInfo } from './OverlayLayers.svelte';
  let { layers, overlayPages = [], m = '', onPick = () => {}, onCrop = null, onCropItem = null, onFilters = null, overlays = [], overlayPrefs = {}, overlayInfo = {}, onOverlayPref = () => {}, fontOptions = [], fontLabel = null, fontChoice = $bindable('default'), cropLabel = 'Crop to a view', alphabets = [], alphabet = $bindable(''), layerId = $bindable(), mode = $bindable(), opacity = $bindable(), contrast = $bindable(), mirror = $bindable(), onClose }: {
    layers: TextLayer[]; overlayPages?: { page: string; label: string }[]; m?: string; onPick?: (page: string) => void;
    onCrop?: (() => void) | null; onCropItem?: (() => void) | null; onFilters?: (() => void) | null;
    overlays?: OverlayMeta[]; overlayPrefs?: Record<string, OverlayPref>; overlayInfo?: Record<string, OverlayInfo>;
    onOverlayPref?: (layer: string, p: OverlayPref) => void;
    fontOptions?: { id: string; label: string }[]; fontLabel?: string | null; fontChoice?: string;
    cropLabel?: string;
    alphabets?: TextLayer[]; alphabet?: string;
    layerId: string; mode: TextMode; opacity: number; contrast: number; mirror: boolean; onClose: () => void;
  } = $props();
  let showPages = $state(false);
  const sections = $derived(extras.toolsSections.filter((x) => !x.when || viewEnabled(feat.f, x.when)));
  const current = $derived(layers.find((l) => l.layer === layerId) ?? layers[0] ?? null);
  const hasBoxes = $derived(!!current?.lines.some((l) => l.box));
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="tools" role="dialog" aria-label="Text and image" tabindex="-1" onkeydown={(e) => e.key === 'Escape' && onClose()}>
  <div class="tools-head">
    <strong>Text and image</strong>
    <button type="button" class="close-btn" aria-label="Close text and image" data-test="tools-close" onclick={onClose}><Icon name="x" size={16} /></button>
  </div>
  <fieldset>
    <legend>Text</legend>
    {#if layers.length === 0}<p class="muted">No transcription layers for this page.</p>{:else}
      {#if layers.length > 1}
        <label>Layer
          <select data-test="layer-choice" disabled={!!alphabet} value={current?.layer ?? ''} onchange={(e) => (layerId = e.currentTarget.value)}>{#each layers as l}<option value={l.layer}>{l.font ? captionFor(l.label, fontLabel) : l.label}</option>{/each}</select>
        </label>
      {:else if current}
        <p class="muted" data-test="layer-name">{current.font ? captionFor(current.label, fontLabel) : current.label}</p>
      {/if}
      {#if alphabets.length}
        <label>Alphabet
          <select data-test="alphabet-choice" value={alphabet} onchange={(e) => (alphabet = e.currentTarget.value)}>
            <option value="">As transcribed (the layer above)</option>
            {#each alphabets as a (a.layer)}<option value={a.layer}>{alphabetName(a.label)}</option>{/each}
          </select>
        </label>
        <p class="muted">Alternative alphabets split the same ink into different signs. Shown in the workshop's own drawn signs, separate from the manuscript fonts.</p>
      {/if}
      {#if fontOptions.length > 1}
        <label>Font
          <select bind:value={fontChoice} data-test="font-choice">{#each fontOptions as o}<option value={o.id}>{o.label}</option>{/each}</select>
        </label>
      {:else if fontLabel}<p class="muted">Font: {fontLabel}</p>{/if}
      <div class="seg" role="radiogroup" aria-label="Text display">
        <button type="button" role="radio" aria-checked={mode === 'off'} class:on={mode === 'off'} onclick={() => (mode = 'off')}>Off</button>
        <button type="button" role="radio" aria-checked={mode === 'overlay'} class:on={mode === 'overlay'} title={hasBoxes ? '' : 'This layer has no line positions on this page; it is shown side by side'} onclick={() => (mode = 'overlay')}>Over image</button>
        <button type="button" role="radio" aria-checked={mode === 'side'} class:on={mode === 'side'} onclick={() => (mode = 'side')}>Side by side</button>
      </div>
      {#if !hasBoxes}<p class="warn">No line positions for this page yet: "Over image" shows the text beside the image here.</p>{/if}
      <button type="button" class="pages-toggle" aria-expanded={showPages} onclick={() => (showPages = !showPages)}>
        "Over image" works on {overlayPages.length} page{overlayPages.length === 1 ? '' : 's'} for this layer {showPages ? '▴' : '▾'}
      </button>
      {#if showPages}
        <div class="pagelist">{#each overlayPages as pg (pg.page)}<button type="button" onclick={() => onPick(pg.page)}>{pg.label}</button>{/each}</div>
      {/if}
      {#if mode === 'overlay'}<label class="check"><input type="checkbox" data-test="text-fit" checked={vt.textFit === 'line'} onchange={(e) => (vt.textFit = e.currentTarget.checked ? 'line' : 'natural')} /> Fit to line (each line runs the width of its box)</label>{/if}
      {#if mode === 'overlay'}<label>Opacity {Math.round(opacity * 100)}%<input type="range" min="0.1" max="1" step="0.05" bind:value={opacity} /></label>{/if}
    {/if}
  </fieldset>
  {#if overlays.length}
    <fieldset>
      <legend>Overlays</legend>
      {#each overlays as o (o.layer)}
        {@const pref = overlayPrefs[o.layer] ?? { on: false, opacity: 0.8 }}
        {@const info = overlayInfo[o.layer]}
        <div class="ovl-row">
          <label class="check"><input type="checkbox" checked={pref.on} onchange={(e) => onOverlayPref(o.layer, { ...pref, on: e.currentTarget.checked })} />
            <span>{o.label} <span class="muted">({o.items} items)</span></span></label>
          {#if pref.on}
            <label>Opacity {Math.round(pref.opacity * 100)}%
              <input type="range" min="0.05" max="1" step="0.05" value={pref.opacity} oninput={(e) => onOverlayPref(o.layer, { ...pref, opacity: Number(e.currentTarget.value) })} /></label>
            {#if info?.loading}<p class="muted">Loading…</p>{/if}
            {#if info?.error}<p class="warn">{info.error}</p>{/if}
            {#if info?.frameMismatch}<p class="warn">This layer's frame has a different shape than the page image; it is stretched to fit.</p>{/if}
            {#if info && info.classes.length}
              <p class="swatches">{#each info.classes as [c, col]}<span><i style:background={col}></i>{c}</span>{/each}</p>
            {/if}
            {#if info?.legend}<p class="muted legend">{info.legend}</p>{/if}
          {/if}
        </div>
      {/each}
    </fieldset>
  {/if}
  {#each sections as sec (sec.id)}
    {#await sec.load() then { default: S }}<S {m} />{/await}
  {/each}
  <fieldset>
    <legend>Image</legend>
    <label>Contrast {contrast.toFixed(1)}×<input type="range" min="0.5" max="3" step="0.1" bind:value={contrast} /></label>
    <label class="check"><input type="checkbox" bind:checked={mirror} /> Mirror (flip left-right)</label>
    {#if onCropItem}<button type="button" class="crop" onclick={onCropItem}>Crop an item to the shelf</button>{/if}
    {#if onCrop}<button type="button" class="crop" onclick={onCrop}>{cropLabel}</button>{/if}
  </fieldset>
</div>

<style>
  .tools { background: var(--panel); border: 1px solid var(--line); border-radius: 12px; padding: 8px 12px 12px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.5); width: min(92vw, 340px); max-width: 100%; box-sizing: border-box; display: grid; gap: 6px; min-width: 0; }
  .tools-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding-bottom: 4px; border-bottom: 1px solid var(--line); position: sticky; top: 0; background: var(--panel); z-index: 1; }
  .tools-head strong { font-size: 0.88rem; color: var(--text); }
  .close-btn { width: 32px; height: 32px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 0.9rem; display: grid; place-items: center; flex: none; }
  fieldset { border: 0; padding: 0; margin: 0; display: grid; gap: 8px; min-width: 0; max-width: 100%; }
  legend { font-weight: 700; font-size: 0.85rem; color: var(--muted); padding: 4px 0; }
  label { display: grid; gap: 4px; font-size: 0.85rem; min-width: 0; max-width: 100%; }
  label.check { display: flex; align-items: center; gap: 8px; min-height: 40px; }
  .check input { width: 20px; height: 20px; accent-color: var(--accent); flex: none; }
  select { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 8px; min-height: 40px; width: 100%; min-width: 0; max-width: 100%; box-sizing: border-box; text-overflow: ellipsis; }
  input[type='range'] { width: 100%; accent-color: var(--accent); min-height: 32px; }
  .seg { display: flex; gap: 4px; }
  .seg button { flex: 1; min-height: 40px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 0.82rem; }
  .seg button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  .seg button:disabled { opacity: 0.35; cursor: default; }
  .muted { color: var(--muted); font-size: 0.78rem; margin: 0; }
  .crop { min-height: 40px; border-radius: 8px; border: 1px solid var(--accent); background: none; color: var(--accent); cursor: pointer; font-weight: 600; }
  .warn { margin: 0; font-size: 0.8rem; color: var(--on-accent); background: var(--accent); border-radius: 8px; padding: 6px 8px; font-weight: 600; }
  .pages-toggle { min-height: 36px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 0.8rem; text-align: left; padding: 0 8px; }
  .pagelist { display: flex; flex-wrap: wrap; gap: 4px; max-height: 160px; overflow-y: auto; }
  .pagelist button { min-height: 32px; min-width: 44px; border-radius: 6px; border: 1px solid var(--line); background: var(--bg); color: var(--text); cursor: pointer; font-size: 0.78rem; }
  .ovl-row { display: grid; gap: 4px; }
  .swatches { display: flex; flex-wrap: wrap; gap: 4px 10px; margin: 0; font-size: 0.78rem; }
  .swatches span { display: inline-flex; align-items: center; gap: 4px; }
  .swatches i { width: 12px; height: 12px; border-radius: 3px; border: 1px solid var(--line); display: inline-block; }
  .legend { white-space: pre-wrap; overflow-wrap: anywhere; }
  button:focus-visible, select:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>
