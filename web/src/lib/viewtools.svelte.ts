// Image tools of the page viewer (rotation, flips, live filter, loupe, crop modes). One shared state:
// the viewer draws from it and the docked viewer toolbar and the command palette change it.
// The orientation and filter are kept per device, so the next page opens the same way.

const load = (k: string, d: string) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const save = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };

export type LiveFilter = 'normal' | 'ink-boost' | 'high-contrast' | 'invert' | 'relief' | 'uv-blue' | 'red-free' | 'binarize';
export const LIVE_FILTERS: { id: LiveFilter; label: string }[] = [
  { id: 'normal', label: 'Original' },
  { id: 'ink-boost', label: 'Ink boost' },
  { id: 'high-contrast', label: 'High contrast, grey' },
  { id: 'invert', label: 'Inverted' },
  { id: 'relief', label: 'Parchment relief' },
  { id: 'uv-blue', label: 'Blue shift' },
  { id: 'red-free', label: 'Red-free' },
  { id: 'binarize', label: 'Black and white' },
];

export const vt = $state({
  rotation: Number(load('ws-view-rot', '0')) || 0,
  flipV: load('ws-view-flipv', '0') === '1',
  invert: load('ws-view-invert', '0') === '1',
  mirror: false,
  contrast: 1,
  /** A live CSS filter id, or `server:<layer>` for a filter layer the server renders. */
  browseFilter: load('ws-browse-filter', 'normal'),
  /** How text over the image fits its line box (`line`: end to end; `natural`: the font's own size). */
  textFit: (load('ws-text-fit', 'line') === 'natural' ? 'natural' : 'line') as 'line' | 'natural',
  angleOpen: false,
  loupeOn: false,
  loupeZoom: 3 as 2 | 3 | 4 | 6,
  loupeLens: 'match' as 'match' | 'ink-boost' | 'invert',
  coneOn: false,
  /** Measure tool: a drag draws a line and reads its length and angle. */
  measureOn: false,
  linesOpen: false,
  symbolsOpen: load('ws-symdock-open', '0') === '1',
  symbolsPlaced: 0,
  aiCropping: false,
  /** Filter layers the server renders for the open page (filled by the viewer). */
  serverLayers: [] as { id: string; label: string }[],
  /** Progress of a server render started by picking a filter: a short note, and whether it failed. */
  layerNote: null as null | { text: string; error: boolean },
  /** Commands the viewer runs itself (zoom, fit, send view): bumped nonce + name. */
  request: null as null | { name: 'zoom-in' | 'zoom-out' | 'fit' | 'send-view'; nonce: number },
});

let started = false;
/** Keep the per-device choices. Call once from the app root (inside a component, so effects can run). */
export function persistViewTools(): void {
  if (started) return;
  started = true;
  $effect.root(() => {
    $effect(() => save('ws-view-rot', String(vt.rotation)));
    $effect(() => save('ws-view-flipv', vt.flipV ? '1' : '0'));
    $effect(() => save('ws-view-invert', vt.invert ? '1' : '0'));
    $effect(() => save('ws-browse-filter', vt.browseFilter));
    $effect(() => save('ws-text-fit', vt.textFit));
    $effect(() => save('ws-symdock-open', vt.symbolsOpen ? '1' : '0'));
  });
}

/** Rotation normalised to -180..180. */
export const normRot = (deg: number) => ((deg % 360) + 540) % 360 - 180;
export const setRotation = (deg: number) => { vt.rotation = normRot(deg); };
export const transformed = () => vt.rotation !== 0 || vt.mirror || vt.flipV || vt.invert || vt.browseFilter !== 'normal' || vt.contrast !== 1;
export function resetTransforms(): void {
  vt.rotation = 0; vt.flipV = false; vt.invert = false; vt.mirror = false; vt.contrast = 1; vt.browseFilter = 'normal';
}
let nonce = 0;
export function viewerRequest(name: 'zoom-in' | 'zoom-out' | 'fit' | 'send-view'): void { vt.request = { name, nonce: ++nonce }; }
