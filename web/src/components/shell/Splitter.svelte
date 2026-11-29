<script lang="ts">
  import { dragTo, keyResize, type PanelSpec } from '../../lib/panels';

  // A drag handle between two panels. Pointer drag, arrow keys (Shift: bigger steps), Home/End,
  // Enter or a double click for the default size. `dir` is +1 for a panel on the left, -1 on the right.
  // `scale` turns px into the panel's unit (the text share uses the stage width).
  let { spec, value = $bindable(), dir, label, scale = 1, onDone = () => {} }: {
    spec: PanelSpec; value: number; dir: 1 | -1; label: string; scale?: number; onDone?: () => void;
  } = $props();

  let start: { x: number; v: number } | null = null;
  let dragging = $state(false);
  function down(e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    start = { x: e.clientX, v: value };
    dragging = true;
    e.preventDefault();
  }
  function move(e: PointerEvent) {
    if (!start) return;
    value = dragTo(spec, start.v, (e.clientX - start.x) / scale, dir);
  }
  function up() { if (start) { start = null; dragging = false; onDone(); } }
  function key(e: KeyboardEvent) {
    const v = keyResize(spec, value, e.key, e.shiftKey, dir);
    if (v === null) return;
    e.preventDefault();
    e.stopPropagation();
    value = v;
    onDone();
  }
  const pct = $derived(Math.round(((value - spec.min) / (spec.max - spec.min)) * 100));
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="split" class:dragging role="separator" aria-orientation="vertical" aria-label={label} tabindex="0"
     aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} title={`${label}: drag, or use the arrow keys`}
     onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onkeydown={key}
     ondblclick={() => { value = spec.def; onDone(); }}></div>

<style>
  .split { position: relative; width: 8px; margin: 0 -4px; z-index: 6; cursor: col-resize; touch-action: none; flex: none; align-self: stretch; }
  .split::after { content: ''; position: absolute; top: 0; bottom: 0; left: 3px; width: 2px; background: transparent; transition: background var(--ws-motion-fast) var(--ws-easing-standard); }
  .split:hover::after, .split.dragging::after { background: var(--ws-color-accent); }
  .split:focus-visible { outline: none; }
  .split:focus-visible::after { background: var(--ws-color-focus); width: 4px; left: 2px; }
</style>
