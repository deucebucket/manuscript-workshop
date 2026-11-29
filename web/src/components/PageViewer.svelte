<script lang="ts">
  import OpenSeadragon from 'openseadragon';
  import { onDestroy, onMount } from 'svelte';
  import { glyphFlagClass, segments } from '../lib/glyphs';
  import { svgUrl } from '../lib/lab';
  import { api, type Annotation, type LineBox, type Page, type PageDetail, type Palette, type Region, type TextLayer, tilesBase } from '../lib/api';
  import { parseLayers, type FilterLayer } from '../lib/layers';
  import { assistantCrop } from '../lib/assistantcrop.svelte';
  import { autogrow } from '../lib/autogrow';
  import { fieldRows, templateFor } from '../lib/palette';
  import { fromNormalized, toNormalized, type Pt } from '../lib/coords';
  import { classifyPress, DRIFT_PX, LONG_PRESS_MS, type PressPoint } from '../lib/gestures';
  import NoteMarkers from './NoteMarkers.svelte';
  import ItemMarkers from './ItemMarkers.svelte';
  import PageSymbols from './PageSymbols.svelte';
  import ItemThumb from './ItemThumb.svelte';
  import {
    allPaletteTags, linksForItem, newItemKey, normalizeRot, normalizeTransform, transformSummary,
    type CompareTarget, type CropBox, type ItemLinkRec, type ItemTransform, type LinkEndpointKind, type SavedItem, type SavedItemRec,
  } from '../lib/items';
  import { toRuns } from '../lib/coverage';
  import OverlayLayers, { type OverlayInfo } from './OverlayLayers.svelte';
  import type { Correction, OverlayMeta, OverlayPref } from '../lib/overlay';

  let { detail, annotations, selectedId, focus, onSelect, onLongPress,
        textLayer = null, overlay = false, opacity = 0.75, highlight = null, onLine = () => {}, fontFamily = null, fontCov = null, fontBorrowed = new Set<number>(),
        contrast = $bindable(1), mirror = $bindable(false), placing = false, onPlace = () => {}, popup = null, canEdit = false,
        onPopupClose = () => {}, onOpenThread = () => {}, onEdit = async () => {}, onDelete = async () => {},
        onCopy = () => {}, quietPlacing = false, palette = null, onPreset = () => {}, onDropTag = () => {},
        cropping = false, onCropDone = () => {},
        itemCropping = $bindable(false), pageItems = [], allItems = [], allLinks = [], pages = [],
        selectedItemKey = null, onSelectItem = () => {}, onSaveItem = async () => {}, onUpdateItem = async () => {},
        onCreateLink = async () => {}, onDeleteLink = async () => {}, onGoPage = () => {}, onCompare = () => {},
        overlays = [], overlayPrefs = {}, onOverlayInfo = () => {}, onMarkWrong = async () => {},
        onOpenChat = () => {} }: {
    detail: PageDetail; annotations: Annotation[]; selectedId: number | null;
    focus: { region: Region | null; nonce: number } | null;
    onSelect: (id: number) => void; onLongPress: (pt: Pt) => void;
    textLayer?: TextLayer | null; overlay?: boolean; opacity?: number; highlight?: string | null;
    onLine?: (n: string) => void; fontFamily?: string | null; fontCov?: Set<number> | null; fontBorrowed?: Set<number>; contrast?: number; mirror?: boolean;
    placing?: boolean; onPlace?: (pt: Pt) => void;
    popup?: Annotation | null; canEdit?: boolean; onPopupClose?: () => void; onOpenThread?: (id: number) => void;
    onEdit?: (id: number, body: string) => Promise<void>; onDelete?: (id: number) => Promise<void>;
    onCopy?: (a: Annotation) => void; quietPlacing?: boolean;
    palette?: Palette | null; onPreset?: (a: Annotation) => void;
    onDropTag?: (tag: string, template: string | null, pt: Pt) => void;
    overlays?: OverlayMeta[]; overlayPrefs?: Record<string, OverlayPref>; onOverlayInfo?: (layer: string, info: OverlayInfo) => void;
    onMarkWrong?: (a: Correction) => Promise<void>;
    cropping?: boolean; onCropDone?: (box: { x: number; y: number; w: number; h: number } | null) => void;
    itemCropping?: boolean; pageItems?: SavedItemRec[]; allItems?: SavedItemRec[]; allLinks?: ItemLinkRec[]; pages?: Page[];
    selectedItemKey?: string | null; onSelectItem?: (key: string | null) => void;
    onSaveItem?: (key: string, data: SavedItem, linkTo?: { kind: LinkEndpointKind; key: string; label: string } | null) => Promise<void>;
    onUpdateItem?: (key: string, data: SavedItem) => Promise<void>;
    onCreateLink?: (fromKind: LinkEndpointKind, fromKey: string, toKind: LinkEndpointKind, toKey: string, label: string) => Promise<void>;
    onDeleteLink?: (linkKey: string) => Promise<void>;
    onGoPage?: (page: string, box?: CropBox | null) => void;
    onCompare?: (a: CompareTarget, b: CompareTarget) => void;
    onOpenChat?: () => void;
  } = $props();
  let popupEl: HTMLDivElement;
  let popupShown = false;
  let editText = $state<string | null>(null);
  let popupBusy = $state(false);
  // While placing a note, the next tap on the page puts it there.
  let placingNow = false;
  $effect(() => { placingNow = placing; });

  let host: HTMLDivElement = $state()!;
  let viewer: any = $state.raw(null);
  let pulse: HTMLElement | null = null;
  let pulseTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingFocus: typeof focus = null;
  let ready = false;
  let hint = $state(true);

  const reduced = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  const imgW = $derived(detail.image.width);
  const imgH = $derived(detail.image.height);

  function pointerToNormalized(clientX: number, clientY: number): Pt {
    const r = host.getBoundingClientRect();
    const vp = viewer.viewport.pointFromPixel(new OpenSeadragon.Point(clientX - r.left, clientY - r.top));
    const px = viewer.world.getItemAt(0).viewportToImageCoordinates(vp);
    return toNormalized(px.x, px.y, imgW, imgH);
  }

  /** A long-press on the page, away from markers, adds a note there. */
  function wireLongPress() {
    const el: HTMLElement = viewer.canvas;
    let down: PressPoint | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let touches = new Set<number>();
    const cancel = () => { clearTimeout(timer); down = null; };
    el.addEventListener('pointerdown', (e) => {
      touches.add(e.pointerId);
      if (touches.size > 1 || (e.target as HTMLElement).closest('.marker') || (e.pointerType === 'mouse' && e.button !== 0)) return cancel();
      const d = { x: e.clientX, y: e.clientY, t: performance.now() };
      down = d;
      timer = setTimeout(() => {
        // Held still for the whole time: judge it as if released now.
        if (down === d && classifyPress(d, { x: d.x, y: d.y, t: d.t + LONG_PRESS_MS }) === 'longpress') {
          navigator.vibrate?.(15);
          onLongPress(pointerToNormalized(d.x, d.y));
          down = null;
        }
      }, LONG_PRESS_MS);
    });
    el.addEventListener('pointermove', (e) => {
      if (down && Math.hypot(e.clientX - down.x, e.clientY - down.y) > DRIFT_PX) cancel();
    });
    const up = (e: PointerEvent) => { touches.delete(e.pointerId); cancel(); };
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
    // A long-press on touch would otherwise open the browser context menu.
    el.addEventListener('contextmenu', (e) => e.preventDefault());
  }

  function flyTo(region: Region | null) {
    if (!viewer || !ready) return;
    if (!region) { viewer.viewport.goHome(reduced()); return; }
    const s = region.shape;
    let b: { x: number; y: number; w: number; h: number };
    if (s.type === 'point') b = { x: s.x - 0.04, y: s.y - 0.04, w: 0.08, h: 0.08 };
    else if (s.type === 'rect') b = s;
    else {
      const xs = s.pts.map((p) => p[0]), ys = s.pts.map((p) => p[1]);
      b = { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    }
    // Pad so the region is not edge to edge.
    const pad = Math.max(b.w, b.h, 0.02) * 0.5;
    const item = viewer.world.getItemAt(0);
    const p0 = fromNormalized(b.x - pad, b.y - pad, imgW, imgH);
    const p1 = fromNormalized(b.x + b.w + pad, b.y + b.h + pad, imgW, imgH);
    const a = item.imageToViewportCoordinates(p0.x, p0.y), z = item.imageToViewportCoordinates(p1.x, p1.y);
    viewer.viewport.fitBoundsWithConstraints(new OpenSeadragon.Rect(a.x, a.y, z.x - a.x, z.y - a.y), reduced());
    showPulse(b);
  }

  function showPulse(b: { x: number; y: number; w: number; h: number }) {
    clearPulse();
    const item = viewer.world.getItemAt(0);
    const p0 = item.imageToViewportCoordinates(b.x * imgW, b.y * imgH);
    const p1 = item.imageToViewportCoordinates((b.x + b.w) * imgW, (b.y + b.h) * imgH);
    const el = document.createElement('div');
    el.className = 'pulse';
    el.setAttribute('aria-hidden', 'true');
    viewer.addOverlay({ element: el, location: new OpenSeadragon.Rect(p0.x, p0.y, Math.max(p1.x - p0.x, 0.02), Math.max(p1.y - p0.y, 0.02)) });
    pulse = el;
    pulseTimer = setTimeout(clearPulse, 3500);
  }

  function clearPulse() {
    clearTimeout(pulseTimer);
    if (pulse && viewer) { try { viewer.removeOverlay(pulse); } catch { /* gone */ } }
    pulse = null;
  }

  onMount(() => {
    const v = OpenSeadragon({
      element: host,
      tileSources: `${tilesBase(detail)}/info.json`,
      showNavigationControl: false,
      showNavigator: false,
      gestureSettingsTouch: { clickToZoom: false, pinchToZoom: true, dblClickToZoom: true, flickEnabled: true },
      gestureSettingsMouse: { clickToZoom: false },
      animationTime: reduced() ? 0 : 0.9,
      visibilityRatio: 0.5,
      minZoomImageRatio: 0.8,
      maxZoomPixelRatio: 3,
      immediateRender: false,
    });
    v.addHandler('canvas-click', (e: any) => {
      if (!placingNow || !e.quick) return;
      e.preventDefaultAction = true;
      const r = host.getBoundingClientRect();
      onPlace(pointerToNormalized(e.originalEvent?.clientX ?? r.left + e.position.x, e.originalEvent?.clientY ?? r.top + e.position.y));
    });
    v.addHandler('open', () => {
      ready = true;
      viewer = v;
      wireLongPress();
      if (pendingFocus) { flyTo(pendingFocus.region); pendingFocus = null; }
    });
    v.addHandler('open-failed', () => { hint = false; });
    return () => { clearPulse(); v.destroy(); };
  });

  // Text overlay: one OSD overlay per line that has a box.
  $effect(() => {
    const v = viewer;
    if (!v || !overlay || !textLayer) return;
    const made: { el: HTMLElement; tracker: any }[] = [];
    const useFont = textLayer.font && fontFamily;
    for (const l of textLayer.lines) {
      if (!l.box) continue;
      const el = document.createElement('div');
      el.className = 'text-line' + (l.n === highlight ? ' on' : '');
      el.style.opacity = String(opacity);
      const span = document.createElement('span');
      const segs = segments(l);
      if (!useFont && segs.length === 1 && !segs[0].low) span.textContent = l.text;
      else for (const g of useFont ? toRuns(segs, fontCov, fontBorrowed) : segs.map((x) => ({ ...x, kind: 'ok' as const }))) {
        const fc = glyphFlagClass(g.flags);
        if (g.kind === 'ok' && !g.low && !fc) { span.append(g.t); continue; }
        const q = document.createElement('i');
        q.className = (g.kind === 'missing' ? 'g-miss' : g.kind === 'borrowed' ? 'g-bor' : g.low ? 'g-low' : 'g-ok') + (fc ? ` ${fc}` : '');
        q.textContent = g.kind === 'missing' ? '?' : g.t;
        if (g.title) q.title = g.title;
        span.appendChild(q);
      }
      if (l.flags?.length) el.classList.add('flagged');
      if (useFont) span.style.fontFamily = `'${fontFamily}'`;
      el.appendChild(span);
      const item = v.world.getItemAt(0);
      const p0 = item.imageToViewportCoordinates(l.box.x * imgW, l.box.y * imgH);
      const p1 = item.imageToViewportCoordinates((l.box.x + l.box.w) * imgW, (l.box.y + l.box.h) * imgH);
      v.addOverlay({ element: el, location: new OpenSeadragon.Rect(p0.x, p0.y, p1.x - p0.x, p1.y - p0.y) });
      const tracker = new OpenSeadragon.MouseTracker({ element: el, clickHandler: (e: any) => { if (e.quick) onLine(l.n); } });
      made.push({ el, tracker });
    }
    return () => {
      for (const m of made) { m.tracker.destroy(); try { v.removeOverlay(m.el); } catch { /* gone */ } }
    };
  });

  $effect(() => { viewer?.viewport.setFlip(mirror); });

  // The popup bubble rides on the marker: an OSD overlay above the point (or the top of a box).
  $effect(() => {
    const v = viewer;
    const a = popup;
    if (!v || !popupEl) return;
    if (!a?.region) {
      if (popupShown) { try { v.removeOverlay(popupEl); } catch { /* gone */ } popupShown = false; }
      return;
    }
    editText = null;
    const s = a.region.shape;
    const anchor = s.type === 'point' ? { x: s.x, y: s.y } : s.type === 'rect' ? { x: s.x + s.w / 2, y: s.y }
      : { x: s.pts.reduce((t, p) => t + p[0], 0) / s.pts.length, y: Math.min(...s.pts.map((p) => p[1])) };
    const loc = v.world.getItemAt(0).imageToViewportCoordinates(anchor.x * imgW, anchor.y * imgH);
    if (popupShown) v.updateOverlay(popupEl, loc, OpenSeadragon.Placement.BOTTOM);
    else { v.addOverlay({ element: popupEl, location: loc, placement: OpenSeadragon.Placement.BOTTOM, checkResize: false }); popupShown = true; }
  });
  // The bubble lives inside OpenSeadragon's overlay layer, whose pointer handling swallows clicks
  // before Svelte's delegated handlers see them; so the bubble listens natively and keeps its
  // events from reaching the viewer (no pan or zoom while using it).
  async function act(name: string) {
    const a = popup;
    if (!a) return;
    if (name === 'close') onPopupClose();
    else if (name === 'copy') onCopy(a);
    else if (name === 'preset') onPreset(a);
    else if (name === 'thread') onOpenThread(a.id);
    else if (name === 'edit') editText = a.body;
    else if (name === 'cancel') editText = null;
    else if (name === 'save' && editText?.trim()) {
      popupBusy = true;
      try { await onEdit(a.id, editText.trim()); editText = null; } finally { popupBusy = false; }
    } else if (name === 'delete') {
      if (!confirm('Delete this note? It stays in the history.')) return;
      popupBusy = true;
      try { await onDelete(a.id); } finally { popupBusy = false; }
    }
  }
  $effect(() => {
    const el = popupEl;
    if (!el) return;
    const stop = (e: Event) => e.stopPropagation();
    const click = (e: Event) => {
      e.stopPropagation();
      const b = (e.target as HTMLElement).closest<HTMLButtonElement>('button[data-act]');
      if (b && !b.disabled) act(b.dataset.act!);
    };
    const kinds = ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'touchstart', 'touchend', 'wheel', 'dblclick'];
    // typing in the edit box must not reach the viewer's keyboard shortcuts (Escape still closes)
    const key = (e: KeyboardEvent) => { if ((e.target as HTMLElement).tagName === 'TEXTAREA' && e.key !== 'Escape') e.stopPropagation(); };
    kinds.forEach((k) => el.addEventListener(k, stop));
    el.addEventListener('click', click);
    el.addEventListener('keydown', key);
    return () => { kinds.forEach((k) => el.removeEventListener(k, stop)); el.removeEventListener('click', click); el.removeEventListener('keydown', key); };
  });
  const when = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });

  // Crop mode: drag a box on the page (the image does not pan meanwhile).
  let cropStart = $state<{ x: number; y: number } | null>(null);
  let cropNow = $state<{ x: number; y: number } | null>(null);
  let aiCropping = $state(false);

  // Reading connections: pending cropped item draft + on-page item connection popup
  let itemDraft = $state<{
    box: CropBox;
    thumbnail: string | null;
    title: string;
    tags: string[];
    customTag: string;
    notes: string;
    transform: ItemTransform;
    linkKind: '' | LinkEndpointKind;
    linkKey: string;
    linkLabel: string;
    saving: boolean;
    error: string | null;
  } | null>(null);

  const itemsByKey = $derived(new Map(allItems.map((x) => [x.key, x])));
  const selectedItem = $derived(selectedItemKey ? itemsByKey.get(selectedItemKey) ?? pageItems.find((x) => x.key === selectedItemKey) ?? null : null);
  const selectedItemLinks = $derived(selectedItem ? linksForItem(allLinks, selectedItem.key, itemsByKey) : []);
  const paletteTags = $derived(allPaletteTags(palette));
  const pageLabel = (p: string) => pages.find((x) => x.page === p)?.label ?? p;

  let popLinkOpen = $state(false);
  let popLinkKind = $state<LinkEndpointKind>('item');
  let popLinkKey = $state('');
  let popLinkLabel = $state('');
  let popTagOpen = $state(false);
  let popCustomTag = $state('');
  let popBusy = $state(false);

  $effect(() => {
    void selectedItemKey;
    popLinkOpen = false; popTagOpen = false; popLinkLabel = ''; popCustomTag = '';
  });

  function captureItemThumbnail(screenRect?: { left: number; top: number; width: number; height: number }): string | null {
    if (!host || !screenRect) return null;
    const r = host.getBoundingClientRect();
    const srcCanvas = host.querySelector<HTMLCanvasElement>('.openseadragon-canvas canvas');
    if (!srcCanvas) return null;
    const dpr = srcCanvas.width / Math.max(1, r.width);
    const sx0 = Math.max(0, screenRect.left);
    const sy0 = Math.max(0, screenRect.top);
    const sw = Math.max(24, Math.min(r.width - sx0, screenRect.width));
    const sh = Math.max(24, Math.min(r.height - sy0, screenRect.height));
    const scaleOut = Math.min(1, 360 / Math.max(sw, sh, 1));
    const out = document.createElement('canvas');
    out.width = Math.max(32, Math.round(sw * scaleOut));
    out.height = Math.max(32, Math.round(sh * scaleOut));
    const g = out.getContext('2d');
    if (!g) return null;
    g.fillStyle = '#14100c';
    g.fillRect(0, 0, out.width, out.height);
    const srcY = flipV ? (r.height - sy0 - sh) * dpr : sy0 * dpr;
    g.drawImage(srcCanvas, sx0 * dpr, srcY, sw * dpr, sh * dpr, 0, 0, out.width, out.height);
    try { return out.toDataURL('image/jpeg', 0.86); } catch { return null; }
  }

  function toggleDraftTag(t: string) {
    if (!itemDraft) return;
    const clean = t.trim();
    if (!clean) return;
    const has = itemDraft.tags.some((x) => x.toLowerCase() === clean.toLowerCase());
    itemDraft = { ...itemDraft, tags: has ? itemDraft.tags.filter((x) => x.toLowerCase() !== clean.toLowerCase()) : [...itemDraft.tags, clean] };
  }

  function addDraftCustomTag() {
    if (!itemDraft || !itemDraft.customTag.trim()) return;
    const clean = itemDraft.customTag.trim();
    if (!itemDraft.tags.some((x) => x.toLowerCase() === clean.toLowerCase())) {
      itemDraft = { ...itemDraft, tags: [...itemDraft.tags, clean], customTag: '' };
    } else {
      itemDraft = { ...itemDraft, customTag: '' };
    }
  }

  async function submitItemDraft() {
    if (!itemDraft) return;
    const d = itemDraft;
    // Include any typed-but-unsubmitted tag in customTag automatically so the user does not have to press Enter twice
    const tags = [...d.tags];
    if (d.customTag.trim() && !tags.some((x) => x.toLowerCase() === d.customTag.trim().toLowerCase())) {
      tags.push(d.customTag.trim());
    }
    const title = d.title.trim() || `${detail.page} crop`;
    const key = newItemKey(detail.page, title, allItems.map((x) => x.key));
    itemDraft = { ...d, saving: true, error: null };
    try {
      const linkTo = d.linkKind && d.linkKey ? { kind: d.linkKind, key: d.linkKey, label: d.linkLabel.trim() || 'related' } : null;
      await onSaveItem(
        key,
        {
          title,
          page: detail.page,
          box: d.box,
          tags,
          notes: d.notes.trim(),
          transform: normalizeTransform(d.transform),
          thumbnail: d.thumbnail,
        },
        linkTo,
      );
      itemDraft = null;
      onSelectItem(key);
    } catch (e) {
      if (itemDraft) itemDraft = { ...itemDraft, saving: false, error: String(e instanceof Error ? e.message : e) };
    }
  }

  async function quickTransformItem(it: SavedItemRec, patch: Partial<ItemTransform>) {
    popBusy = true;
    try {
      const next = normalizeTransform({ ...it.data.transform, ...patch });
      await onUpdateItem(it.key, { ...it.data, transform: next });
    } finally { popBusy = false; }
  }

  async function quickToggleItemTag(it: SavedItemRec, tag: string) {
    const clean = tag.trim();
    if (!clean) return;
    popBusy = true;
    try {
      const has = it.data.tags.some((t) => t.toLowerCase() === clean.toLowerCase());
      const tags = has ? it.data.tags.filter((t) => t.toLowerCase() !== clean.toLowerCase()) : [...it.data.tags, clean];
      await onUpdateItem(it.key, { ...it.data, tags });
    } finally { popBusy = false; }
  }

  async function submitPopLink(it: SavedItemRec) {
    if (!popLinkKey) return;
    popBusy = true;
    try {
      await onCreateLink('item', it.key, popLinkKind, popLinkKey, popLinkLabel.trim() || 'related');
      popLinkLabel = '';
      popLinkOpen = false;
    } finally { popBusy = false; }
  }

  // Viewport-clamped anchor position for the on-page item connection popup
  const itemPopupPos = $derived.by(() => {
    const it = selectedItem;
    const v = viewer;
    if (!it || !v || !host || !v.world?.getItemAt(0)) return null;
    try {
      const b = it.data.box;
      const vp = v.world.getItemAt(0).imageToViewportCoordinates((b.x + b.w / 2) * imgW, b.y * imgH);
      const px = v.viewport.viewportToViewerElementCoordinates(vp);
      const w = host.clientWidth || 800;
      const h = host.clientHeight || 600;
      const popW = Math.min(340, w - 20);
      const left = Math.max(10, Math.min(w - popW - 10, px.x - popW / 2));
      const top = Math.max(10, Math.min(h - 360, px.y > h * 0.52 ? px.y - 310 : px.y + 28));
      return { left, top };
    } catch {
      return { left: 16, top: 16 };
    }
  });

  // ---- Professional Viewer HUD: 360° rotation, flipV, invert, persistent book-wide filter, loupe magnifying glass, and vms-spatial cone
  const loadPref = (k: string, def: string) => { try { return localStorage.getItem(k) ?? def; } catch { return def; } };
  const savePref = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* no storage */ } };
  let rotation = $state(Number(loadPref('ws-view-rot', '0')) || 0);
  let flipV = $state(loadPref('ws-view-flipv', '0') === '1');
  let invert = $state(loadPref('ws-view-invert', '0') === '1');
  let browseFilter = $state(loadPref('ws-browse-filter', 'normal'));
  let showAngleSlider = $state(false);
  let serverLayers = $state<FilterLayer[]>([]);
  let activeTileSource = $state('');

  // Mouse magnifying glass (Loupe)
  let loupeOn = $state(false);
  let loupeZoom = $state<2 | 3 | 4 | 6>(3);
  let loupeLensFilter = $state<'match' | 'ink-boost' | 'invert'>('match');
  let loupeCanvas: HTMLCanvasElement | undefined = $state();
  let loupePos = $state<{ x: number; y: number; nx: number; ny: number } | null>(null);

  // vms-spatial 45° upstream viewing cone inspector (3 word-widths left, 8 lines up at 45°)
  let spatialConeOn = $state(false);
  let spatialTarget = $state<{ x: number; y: number; nx: number; ny: number; line: string; wordsInCone: string[] } | null>(null);

  $effect(() => { savePref('ws-view-rot', String(rotation)); viewer?.viewport?.setRotation?.(rotation); });
  $effect(() => { savePref('ws-view-flipv', flipV ? '1' : '0'); });
  $effect(() => { savePref('ws-view-invert', invert ? '1' : '0'); });
  $effect(() => { savePref('ws-browse-filter', browseFilter); });

  // Load server-side filter tile layers for the current page so book-wide filter browsing can use pre-rendered layers too.
  $effect(() => {
    const mm = detail.manuscript, pp = detail.page;
    api.pageLayers(mm, pp, false).then((raw) => {
      const parsed = parseLayers(raw, mm, pp);
      serverLayers = parsed.layers;
    }).catch(() => { serverLayers = []; });
  });

  // Switch OpenSeadragon tileSource when browseFilter selects a server layer (e.g. server:erasure, server:clahe2.5, server:inkonly)
  $effect(() => {
    const v = viewer;
    const bf = browseFilter;
    const layers = serverLayers;
    if (!v || !ready) return;
    let targetTiles = `${tilesBase(detail)}/info.json`;
    if (bf.startsWith('server:')) {
      const wantId = bf.slice(7);
      const found = layers.find((l) => l.id === wantId);
      if (found) {
        targetTiles = `${found.base}/info.json`;
      } else {
        // Trigger background render on demand
        api.pageLayers(detail.manuscript, detail.page, true).then((raw) => {
          serverLayers = parseLayers(raw, detail.manuscript, detail.page).layers;
        }).catch(() => {});
      }
    }
    if (activeTileSource && activeTileSource !== targetTiles) {
      const bounds = v.viewport.getBounds();
      activeTileSource = targetTiles;
      v.open(targetTiles);
      v.addOnceHandler('open', () => {
        try { v.viewport.fitBounds(bounds, true); v.viewport.setRotation(rotation); v.viewport.setFlip(mirror); } catch { /* ok */ }
      });
    } else if (!activeTileSource) {
      activeTileSource = targetTiles;
    }
  });

  const computedCssFilter = $derived.by(() => {
    const parts: string[] = [];
    let c = contrast;
    let inv = invert;
    if (browseFilter === 'invert') inv = !inv;
    else if (browseFilter === 'ink-boost') { c = Math.max(1.85, c * 1.75); parts.push('brightness(0.93)', 'saturate(1.35)'); }
    else if (browseFilter === 'high-contrast') { c = Math.max(2.4, c * 2.2); parts.push('grayscale(1)'); }
    else if (browseFilter === 'relief') { c = Math.max(1.85, c * 1.6); parts.push('sepia(0.35)', 'saturate(0.6)', 'brightness(1.04)'); }
    else if (browseFilter === 'uv-blue') { c = Math.max(1.65, c * 1.5); parts.push('hue-rotate(195deg)', 'saturate(2.2)'); }
    else if (browseFilter === 'red-free') { c = Math.max(1.55, c * 1.4); parts.push('hue-rotate(95deg)', 'saturate(1.8)'); }
    else if (browseFilter === 'binarize') { c = Math.max(4.2, c * 3.5); parts.push('grayscale(1)', 'brightness(1.12)'); }
    if (c !== 1) parts.unshift(`contrast(${c.toFixed(2)})`);
    if (inv) parts.push('invert(1)');
    return parts.length ? parts.join(' ') : null;
  });

  function setRot(deg: number) {
    rotation = ((deg % 360) + 540) % 360 - 180;
  }
  function resetTransforms() {
    rotation = 0; flipV = false; invert = false; mirror = false; contrast = 1; browseFilter = 'normal';
  }

  function updateLoupeAndSpatial(e: PointerEvent | MouseEvent) {
    if ((!loupeOn && !spatialConeOn) || !host || !viewer || !ready) return;
    const r = host.getBoundingClientRect();
    const x = e.clientX - r.left, y = e.clientY - r.top;
    if (x < 0 || y < 0 || x > r.width || y > r.height) { loupePos = null; return; }
    const norm = pointerToNormalized(e.clientX, e.clientY);
    if (loupeOn) {
      loupePos = { x, y, nx: norm.x, ny: norm.y };
      queueMicrotask(() => {
        if (!loupeCanvas || !host) return;
        const srcCanvas = host.querySelector<HTMLCanvasElement>('.openseadragon-canvas canvas');
        if (!srcCanvas) return;
        const g = loupeCanvas.getContext('2d');
        if (!g) return;
        const dpr = srcCanvas.width / Math.max(1, r.width);
        const sx = (flipV ? x : x) * dpr;
        const sy = (flipV ? r.height - y : y) * dpr;
        const span = (loupeCanvas.width / loupeZoom) * dpr;
        g.save();
        g.clearRect(0, 0, loupeCanvas.width, loupeCanvas.height);
        g.fillStyle = '#14100c';
        g.fillRect(0, 0, loupeCanvas.width, loupeCanvas.height);
        const lFilter =
          loupeLensFilter === 'invert'
            ? `${computedCssFilter ?? ''} invert(1) contrast(1.4)`.trim()
            : loupeLensFilter === 'ink-boost'
              ? 'contrast(2.3) brightness(0.92) saturate(1.4)'
              : (computedCssFilter ?? 'none');
        g.filter = lFilter;
        if (flipV) {
          g.translate(0, loupeCanvas.height);
          g.scale(1, -1);
        }
        g.drawImage(
          srcCanvas,
          sx - span / 2,
          sy - span / 2,
          span,
          span,
          0,
          0,
          loupeCanvas.width,
          loupeCanvas.height,
        );
        g.restore();
        // Crosshair
        const mid = loupeCanvas.width / 2;
        g.strokeStyle = 'rgba(232, 176, 75, 0.85)';
        g.lineWidth = 1.25;
        g.beginPath();
        g.moveTo(mid - 18, mid); g.lineTo(mid + 18, mid);
        g.moveTo(mid, mid - 18); g.lineTo(mid, mid + 18);
        g.stroke();
      });
    }
    if (spatialConeOn && textLayer?.lines?.length) {
      // Find words in vms-spatial 45° upstream viewing cone (3 word widths left ~0.18, 8 lines up ~0.22 at 45°)
      let curLine = '';
      const wordsInCone: string[] = [];
      for (const l of textLayer.lines) {
        if (!l.box) continue;
        const ly = l.box.y + l.box.h / 2;
        if (norm.y >= l.box.y && norm.y <= l.box.y + l.box.h) {
          curLine = `${l.n}: ${l.text.slice(0, 48)}`;
        }
        const dy = norm.y - ly;
        if (dy >= -0.015 && dy <= 0.22) {
          const words = l.text.split(/[.\s]+/).filter(Boolean);
          const wStep = l.box.w / Math.max(1, words.length);
          words.forEach((w, idx) => {
            const wx = l.box!.x + (idx + 0.5) * wStep;
            const dx = wx - norm.x;
            const inLeft = Math.abs(dy) < 0.025 && dx < 0 && dx >= -0.18;
            const inUpCone = dy > 0.015 && Math.abs(dx) <= dy * 1.05 + 0.04;
            if (inLeft || inUpCone) wordsInCone.push(w);
          });
        }
      }
      spatialTarget = { x, y, nx: norm.x, ny: norm.y, line: curLine || `(${Math.round(norm.x * 100)}%, ${Math.round(norm.y * 100)}%)`, wordsInCone: wordsInCone.slice(-18) };
    }
  }

  /** Capture an oriented, mirrored, flipped, inverted, filtered PNG crop and send it straight to the assistant chat. */
  function captureOrientedCropToAi(
    normBox: { x: number; y: number; w: number; h: number },
    screenRect?: { left: number; top: number; width: number; height: number },
  ) {
    if (!host) return;
    const r = host.getBoundingClientRect();
    const srcCanvas = host.querySelector<HTMLCanvasElement>('.openseadragon-canvas canvas');
    const sx0 = screenRect ? Math.max(0, screenRect.left) : 0;
    const sy0 = screenRect ? Math.max(0, screenRect.top) : 0;
    const sw = screenRect ? Math.max(32, Math.min(r.width - sx0, screenRect.width)) : r.width;
    const sh = screenRect ? Math.max(32, Math.min(r.height - sy0, screenRect.height)) : r.height;
    let dataUrl = '';
    if (srcCanvas) {
      const dpr = srcCanvas.width / Math.max(1, r.width);
      const out = document.createElement('canvas');
      const scaleOut = Math.min(1, 720 / Math.max(sw, sh, 1));
      out.width = Math.max(48, Math.round(sw * scaleOut));
      out.height = Math.max(48, Math.round(sh * scaleOut));
      const g = out.getContext('2d');
      if (g) {
        g.fillStyle = '#14100c';
        g.fillRect(0, 0, out.width, out.height);
        if (computedCssFilter) g.filter = computedCssFilter;
        if (flipV) {
          g.translate(0, out.height);
          g.scale(1, -1);
        }
        const srcY = flipV ? (r.height - sy0 - sh) * dpr : sy0 * dpr;
        g.drawImage(srcCanvas, sx0 * dpr, srcY, sw * dpr, sh * dpr, 0, 0, out.width, out.height);
        dataUrl = out.toDataURL('image/png');
      }
    }
    const x1 = normBox.x + normBox.w, y1 = normBox.y + normBox.h;
    const lines: string[] = [];
    if (textLayer?.lines?.length) {
      for (const l of textLayer.lines) {
        if (!l.box) continue;
        const ox = Math.max(0, Math.min(x1, l.box.x + l.box.w) - Math.max(normBox.x, l.box.x));
        const oy = Math.max(0, Math.min(y1, l.box.y + l.box.h) - Math.max(normBox.y, l.box.y));
        if (ox > 0 && oy > 0) lines.push(`${l.n}: ${l.text}`);
      }
    }
    assistantCrop.crop = {
      m: detail.manuscript,
      page: detail.page,
      dataUrl,
      box: normBox,
      rotation,
      mirror,
      flipV,
      invert,
      filter: browseFilter,
      contrast,
      lines: lines.slice(0, 12),
    };
    onOpenChat();
  }

  // The symbol library while reading, and symbols placed on this page (PageSymbols).
  let symDockOpen = $state((() => { try { return localStorage.getItem('ws-symdock-open') === '1'; } catch { return false; } })());
  let symPlaced = $state(0);
  let symInset = $state({ left: 0, right: 0 });
  // room taken by a docked symbol library
  let pageSyms: PageSymbols | undefined = $state();

  // Symbol Lab overlay on any manuscript page: drag, resize, rotate, and draw over the folio.
  let symOvl = $state<{
    svg: string; name: string; x: number; y: number; size: number; rotation: number;
    opacity: number; flipX: boolean; drawMode: boolean; strokes: [number, number][][];
  } | null>(null);
  let symDrag = $state<{ kind: 'move' | 'resize' | 'draw'; x0: number; y0: number; sx0: number; sy0: number; size0: number } | null>(null);

  onMount(() => {
    try {
      const raw = sessionStorage.getItem('ws-page-symbol-overlay');
      if (raw) {
        const parsed = JSON.parse(raw);
        if (!parsed.m || parsed.m === detail.manuscript) {
          symOvl = {
            svg: parsed.svg, name: parsed.name || 'Symbol', x: 260, y: 220, size: 180,
            rotation: 0, opacity: 0.85, flipX: false, drawMode: false, strokes: [],
          };
        }
      }
    } catch { /* no storage */ }
  });
  function clearSymOverlay() {
    symOvl = null;
    try { sessionStorage.removeItem('ws-page-symbol-overlay'); } catch { /* no storage */ }
  }
  function symDown(e: PointerEvent, kind: 'move' | 'resize' | 'draw') {
    if (!symOvl || (e.pointerType === 'mouse' && e.button !== 0)) return;
    e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    if (kind === 'draw') {
      const r = host.getBoundingClientRect();
      symOvl = { ...symOvl, strokes: [...symOvl.strokes, [[e.clientX - r.left, e.clientY - r.top]]] };
    }
    symDrag = { kind, x0: e.clientX, y0: e.clientY, sx0: symOvl.x, sy0: symOvl.y, size0: symOvl.size };
  }
  function symMove(e: PointerEvent) {
    if (!symDrag || !symOvl) return;
    e.stopPropagation();
    if (symDrag.kind === 'move') {
      symOvl = { ...symOvl, x: symDrag.sx0 + (e.clientX - symDrag.x0), y: symDrag.sy0 + (e.clientY - symDrag.y0) };
    } else if (symDrag.kind === 'resize') {
      const d = (e.clientX - symDrag.x0) + (e.clientY - symDrag.y0);
      symOvl = { ...symOvl, size: Math.max(28, Math.min(900, symDrag.size0 + d)) };
    } else if (symDrag.kind === 'draw' && symOvl.strokes.length) {
      const r = host.getBoundingClientRect();
      const strokes = [...symOvl.strokes];
      strokes[strokes.length - 1] = [...strokes[strokes.length - 1], [e.clientX - r.left, e.clientY - r.top]];
      symOvl = { ...symOvl, strokes };
    }
  }
  function symUp() { symDrag = null; }
  function symWheel(e: WheelEvent) {
    if (!symOvl) return;
    e.preventDefault(); e.stopPropagation();
    const factor = e.deltaY < 0 ? 1.12 : 1 / 1.12;
    symOvl = { ...symOvl, size: Math.max(28, Math.min(900, Math.round(symOvl.size * factor))) };
  }
  function cropDown(e: PointerEvent) { (e.currentTarget as Element).setPointerCapture(e.pointerId); cropStart = { x: e.clientX, y: e.clientY }; cropNow = cropStart; }
  function cropMove(e: PointerEvent) { if (cropStart) cropNow = { x: e.clientX, y: e.clientY }; }
  function cropUp() {
    if (!cropStart || !cropNow || !viewer) { cropStart = null; aiCropping = false; itemCropping = false; return; }
    const rect = cropRect;
    const a = pointerToNormalized(cropStart.x, cropStart.y), b = pointerToNormalized(cropNow.x, cropNow.y);
    cropStart = null; cropNow = null;
    const clamp = (v: number) => Math.min(1, Math.max(0, v));
    const x0 = clamp(Math.min(a.x, b.x)), y0 = clamp(Math.min(a.y, b.y)), x1 = clamp(Math.max(a.x, b.x)), y1 = clamp(Math.max(a.y, b.y));
    const box = x1 - x0 > 0.003 && y1 - y0 > 0.003 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
    if (aiCropping) {
      aiCropping = false;
      if (box) captureOrientedCropToAi(box, rect ?? undefined);
      return;
    }
    if (itemCropping) {
      itemCropping = false;
      if (box) {
        const thumb = captureItemThumbnail(rect ?? undefined);
        itemDraft = {
          box,
          thumbnail: thumb,
          title: `${detail.page} item`,
          tags: [],
          customTag: '',
          notes: '',
          transform: normalizeTransform({ rotation: 0, invert: false, mirror: false, flip_v: false, contrast: 1, filter: 'normal' }),
          linkKind: '',
          linkKey: allItems[0]?.key ?? '',
          linkLabel: '',
          saving: false,
          error: null,
        };
      }
      return;
    }
    onCropDone(box);
  }
  const cropRect = $derived.by(() => {
    if (!cropStart || !cropNow || !host) return null;
    const r = host.getBoundingClientRect();
    return { left: Math.min(cropStart.x, cropNow.x) - r.left, top: Math.min(cropStart.y, cropNow.y) - r.top, width: Math.abs(cropNow.x - cropStart.x), height: Math.abs(cropNow.y - cropStart.y) };
  });

  /** Fly to a line box (normalized coordinates). */
  export function flyToBox(b: LineBox) {
    flyTo({ image: detail.image.sha256, shape: { type: 'rect', x: b.x, y: b.y, w: b.w, h: b.h } });
  }

  let lastNonce = -1;
  $effect(() => {
    if (!focus || focus.nonce === lastNonce) return;
    lastNonce = focus.nonce;
    if (ready) flyTo(focus.region); else pendingFocus = focus;
  });

  export function zoomBy(f: number) { viewer?.viewport.zoomBy(f); viewer?.viewport.applyConstraints(); }
  export function home() { viewer?.viewport.goHome(reduced()); }
  export function centerPoint(): Pt | null {
    if (!viewer) return null;
    const c = viewer.viewport.getCenter();
    const px = viewer.world.getItemAt(0).viewportToImageCoordinates(c);
    return toNormalized(px.x, px.y, imgW, imgH);
  }
  $effect(() => { if (viewer) setTimeout(() => (hint = false), 6000); });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="wrap" onpointermove={updateLoupeAndSpatial} onpointerleave={() => { loupePos = null; }}
     ondragover={(e) => { if (e.dataTransfer?.types.includes('application/x-ws-tag') || e.dataTransfer?.types.includes('application/x-ws-symbol') || e.dataTransfer?.types.includes('text/plain')) { e.preventDefault(); if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'; } }}
     ondrop={(e) => {
       const symKey = e.dataTransfer?.getData('application/x-ws-symbol');
       if (symKey) { e.preventDefault(); pageSyms?.dropAt(e.clientX, e.clientY, symKey); return; }
       const raw = e.dataTransfer?.getData('application/x-ws-tag');
       const text = raw ? JSON.parse(raw) : { tag: e.dataTransfer?.getData('text/plain') ?? '', template: null };
       if (!viewer || !text.tag?.trim()) return;
       e.preventDefault();
       onDropTag(text.tag.trim(), text.template, pointerToNormalized(e.clientX, e.clientY));
     }}>
  <div class="osd" style:left={symInset.left ? `${symInset.left}px` : null} style:right={symInset.right ? `${symInset.right}px` : null} style:filter={computedCssFilter} style:transform={flipV ? 'scaleY(-1)' : null} bind:this={host} role="application" aria-label="Page image. Pinch or scroll to zoom, drag to pan. Press and hold to add a note."></div>
  {#if viewer}
    <NoteMarkers {viewer} imageW={imgW} imageH={imgH} {annotations} {selectedId} {onSelect} />
    <ItemMarkers {viewer} imageW={imgW} imageH={imgH} items={pageItems} links={allLinks} {selectedItemKey} onSelectItem={(k) => onSelectItem(selectedItemKey === k ? null : k)} />
    <OverlayLayers {viewer} imageW={imgW} imageH={imgH} m={detail.manuscript} p={detail.page} metas={overlays} prefs={overlayPrefs}
                   {mirror} {placing} onInfo={onOverlayInfo} {onMarkWrong} />
    <PageSymbols bind:this={pageSyms} {viewer} m={detail.manuscript} page={detail.page} imageW={imgW} imageH={imgH} bind:open={symDockOpen} bind:count={symPlaced} bind:inset={symInset} />
  {/if}
  {#if hint && viewer && !placing}<p class="hint" aria-hidden="true">Tap a marker to read. Press + then tap a spot to pin a note (or press and hold).</p>{/if}
  {#if cropping || aiCropping || itemCropping}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="cropper" data-test={itemCropping ? 'item-cropper' : aiCropping ? 'ai-cropper' : 'lab-cropper'} onpointerdown={cropDown} onpointermove={cropMove} onpointerup={cropUp} onpointercancel={() => { cropStart = null; aiCropping = false; itemCropping = false; }}>
      <p class="hint placing">{itemCropping ? '📌 Drag a box around the motif/object to crop, tag & shelve it. Esc to cancel.' : aiCropping ? '🤖 Drag a box around what you want the assistant to inspect (with your rotation & filter). Esc to cancel.' : 'Drag a box around what you want in the Symbol Lab. Esc to cancel.'}</p>
      {#if cropRect}<div class="cropbox" style:left={`${cropRect.left}px`} style:top={`${cropRect.top}px`} style:width={`${cropRect.width}px`} style:height={`${cropRect.height}px`}></div>{/if}
    </div>
  {/if}
  {#if loupeOn && loupePos}
    <div class="loupe-lens" data-test="viewer-loupe-lens"
         style:left={`${Math.max(115, Math.min((host?.clientWidth ?? 400) - 115, loupePos.x))}px`}
         style:top={`${Math.max(115, Math.min((host?.clientHeight ?? 400) - 115, loupePos.y))}px`}>
      <canvas bind:this={loupeCanvas} width="220" height="220"></canvas>
      <span class="loupe-badge">{loupeZoom}× · {Math.round(loupePos.nx * 100)}%,{Math.round(loupePos.ny * 100)}%</span>
    </div>
  {/if}
  {#if spatialConeOn && spatialTarget}
    <svg class="spatial-cone-svg" data-test="spatial-cone-overlay" aria-hidden="true">
      <polygon points={`${spatialTarget.x},${spatialTarget.y} ${Math.max(0, spatialTarget.x - 190)},${Math.max(0, spatialTarget.y - 190)} ${Math.min(host?.clientWidth ?? 1200, spatialTarget.x + 190)},${Math.max(0, spatialTarget.y - 190)}`}
               fill="rgba(70, 214, 200, 0.14)" stroke="#46d6c8" stroke-width="1.5" stroke-dasharray="5 3" />
      <rect x={Math.max(0, spatialTarget.x - 160)} y={Math.max(0, spatialTarget.y - 16)} width="160" height="32"
            fill="rgba(232, 176, 75, 0.16)" stroke="#e8b04b" stroke-width="1.5" stroke-dasharray="4 3" rx="4" />
    </svg>
    <div class="spatial-card" data-test="spatial-cone-card">
      <strong>📐 vms-spatial 45° Upstream Cone · {spatialTarget.line}</strong>
      <small>{spatialTarget.wordsInCone.length ? `Words in view (3 left, 8 lines up): ${spatialTarget.wordsInCone.join(' · ')}` : 'Move over boxed transcription lines to inspect upstream spatial pool'}</small>
    </div>
  {/if}
  {#if placing && !quietPlacing}<p class="hint placing" role="status">Tap the spot on the page for your note. Esc or + again to cancel.</p>{/if}
  {#if symOvl}
    {#if symOvl.strokes.length || symOvl.drawMode}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <svg class="sym-draw-layer" class:active={symOvl.drawMode} data-test="page-draw-canvas"
           onpointerdown={(e) => symOvl?.drawMode && symDown(e, 'draw')} onpointermove={symMove} onpointerup={symUp} onpointercancel={symUp}>
        {#each symOvl.strokes as pts}
          {#if pts.length > 1}
            <polyline fill="none" stroke="#e8b04b" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round" points={pts.map((p) => `${p[0]},${p[1]}`).join(' ')} />
          {/if}
        {/each}
      </svg>
    {/if}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="sym-ovl-item" data-test="page-symbol-overlay"
         style:left={`${symOvl.x}px`} style:top={`${symOvl.y}px`} style:width={`${symOvl.size}px`} style:height={`${symOvl.size}px`}
         style:opacity={symOvl.opacity}
         onpointerdown={(e) => symDown(e, 'move')} onpointermove={symMove} onpointerup={symUp} onpointercancel={symUp} onwheel={symWheel}>
      <img src={svgUrl(symOvl.svg)} alt={symOvl.name} draggable="false"
           style:transform={`rotate(${symOvl.rotation}deg) scaleX(${symOvl.flipX ? -1 : 1})`} />
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="sym-corner" data-test="page-symbol-resize" title="Drag to resize symbol"
           onpointerdown={(e) => symDown(e, 'resize')} onpointermove={symMove} onpointerup={symUp} onpointercancel={symUp}>⤡</div>
    </div>
    <div class="sym-ovl-bar" role="toolbar" aria-label="Symbol overlay controls" data-test="page-symbol-toolbar">
      <strong class="sym-title">Symbol: {symOvl.name}</strong>
      <button type="button" title="Smaller" onclick={() => { if (symOvl) symOvl = { ...symOvl, size: Math.max(28, Math.round(symOvl.size / 1.18)) }; }}>−</button>
      <button type="button" title="Larger" onclick={() => { if (symOvl) symOvl = { ...symOvl, size: Math.min(900, Math.round(symOvl.size * 1.18)) }; }}>＋</button>
      <button type="button" title="Rotate left 15°" onclick={() => { if (symOvl) symOvl = { ...symOvl, rotation: symOvl.rotation - 15 }; }}>↺</button>
      <button type="button" title="Rotate right 15°" onclick={() => { if (symOvl) symOvl = { ...symOvl, rotation: symOvl.rotation + 15 }; }}>↻</button>
      <button type="button" title="Flip horizontal" onclick={() => { if (symOvl) symOvl = { ...symOvl, flipX: !symOvl.flipX }; }}>⇋</button>
      <button type="button" class:on={symOvl.drawMode} data-test="page-draw-toggle" title="Freehand draw over the manuscript page"
              onclick={() => { if (symOvl) symOvl = { ...symOvl, drawMode: !symOvl.drawMode }; }}>✏ Draw</button>
      {#if symOvl.strokes.length}
        <button type="button" title="Undo stroke" onclick={() => { if (symOvl) symOvl = { ...symOvl, strokes: symOvl.strokes.slice(0, -1) }; }}>↶</button>
      {/if}
      <input type="range" min="0.15" max="1" step="0.05" aria-label="Symbol opacity" value={symOvl.opacity}
             oninput={(e) => { if (symOvl) symOvl = { ...symOvl, opacity: Number(e.currentTarget.value) }; }} />
      <a class="sym-back" href={`#/m/${encodeURIComponent(detail.manuscript)}/lab`}>Symbol Lab</a>
      <button type="button" aria-label="Close symbol overlay" data-test="page-symbol-close" onclick={clearSymOverlay}>✕</button>
    </div>
  {/if}
  <!-- Hovering Professional HUD Toolbar -->
  <div class="viewer-hud" role="toolbar" aria-label="Viewer controls" data-test="viewer-hud"
       style:left={symInset.left || symInset.right ? `calc(50% + ${(symInset.left - symInset.right) / 2}px)` : null}
       style:max-width={symInset.left || symInset.right ? `calc(100% - ${140 + symInset.left + symInset.right}px)` : null}>
    <button type="button" class="hud-btn" class:on={loupeOn} data-test="hud-loupe" title="Magnifying glass mouse cursor (Loupe)"
            onclick={() => { loupeOn = !loupeOn; if (!loupeOn) loupePos = null; }}>🔍 Loupe</button>
    {#if loupeOn}
      <button type="button" class="hud-btn tiny" data-test="hud-loupe-zoom" title="Cycle magnifying glass zoom (2x..6x)"
              onclick={() => (loupeZoom = loupeZoom === 2 ? 3 : loupeZoom === 3 ? 4 : loupeZoom === 4 ? 6 : 2)}>{loupeZoom}×</button>
      <button type="button" class="hud-btn tiny" data-test="hud-loupe-filter" title="Lens filter mode"
              onclick={() => (loupeLensFilter = loupeLensFilter === 'match' ? 'ink-boost' : loupeLensFilter === 'ink-boost' ? 'invert' : 'match')}>{loupeLensFilter === 'match' ? 'Lens: Match' : loupeLensFilter === 'ink-boost' ? 'Lens: Ink' : 'Lens: Inv'}</button>
    {/if}
    <span class="hud-sep"></span>
    <button type="button" class="hud-btn" data-test="hud-rot-left" title="Rotate 90° counter-clockwise" onclick={() => setRot(rotation - 90)}>↺ −90°</button>
    <button type="button" class="hud-btn" data-test="hud-rot-right" title="Rotate 90° clockwise" onclick={() => setRot(rotation + 90)}>↻ +90°</button>
    <button type="button" class="hud-btn" class:on={Math.abs(rotation) === 180} data-test="hud-rot-180" title="Flip upside-down (180°)" onclick={() => setRot(Math.abs(rotation) === 180 ? 0 : 180)}>180°</button>
    <button type="button" class="hud-btn tiny" class:on={showAngleSlider || (rotation !== 0 && rotation % 90 !== 0)} data-test="hud-angle-toggle" title="Free rotation angle slider"
            onclick={() => (showAngleSlider = !showAngleSlider)}>{rotation}°</button>
    {#if showAngleSlider}
      <input class="hud-range" type="range" min="-180" max="180" step="1" aria-label="Rotation angle" bind:value={rotation} />
    {/if}
    <button type="button" class="hud-btn" class:on={mirror} data-test="hud-mirror" title="Mirror horizontal (flip left-right)" onclick={() => (mirror = !mirror)}>⇋ Mirror</button>
    <button type="button" class="hud-btn" class:on={flipV} data-test="hud-flipv" title="Flip vertical (top-bottom)" onclick={() => (flipV = !flipV)}>⇅ Flip V</button>
    <button type="button" class="hud-btn" class:on={invert || browseFilter === 'invert'} data-test="hud-invert" title="Invert image colours" onclick={() => (invert = !invert)}>◑ Invert</button>
    <span class="hud-sep"></span>
    <select class="hud-sel" aria-label="Browse book in filter" data-test="hud-filter-select" bind:value={browseFilter} title="Pick a filter to browse the entire book in">
      <optgroup label="Instant Live Filters">
        <option value="normal">◐ Filter: Original</option>
        <option value="ink-boost">◐ Ink Boost</option>
        <option value="high-contrast">◐ High Contrast B&amp;W</option>
        <option value="invert">◐ Inverted</option>
        <option value="relief">◐ Parchment Relief</option>
        <option value="uv-blue">◐ UV / Blue Ink</option>
        <option value="red-free">◐ Red-Free Ink</option>
        <option value="binarize">◐ Binarized Ink</option>
      </optgroup>
      <optgroup label="Server filters">
        <option value="server:redfree">✦ Red-free high contrast</option>
        <option value="server:erasure">✦ Erasure / Faint Ink</option>
        <option value="server:clahe2.5">✦ CLAHE 2.5</option>
        <option value="server:inkprob">✦ Ink Probability</option>
        <option value="server:inkonly">✦ Ink Only</option>
        <option value="server:gamma4">✦ Gamma 4</option>
        <option value="server:gamma2">✦ Gamma 2</option>
        <option value="server:gamma6">✦ Gamma 6</option>
        <option value="server:inverted">✦ Server Inverted</option>
      </optgroup>
    </select>
    <button type="button" class="hud-btn" class:on={spatialConeOn} data-test="hud-spatial" title="Toggle vms-spatial 45° upstream viewing cone"
            onclick={() => { spatialConeOn = !spatialConeOn; if (!spatialConeOn) spatialTarget = null; }}>📐 Cone</button>
    <span class="hud-sep"></span>
    <button type="button" class="hud-btn" class:on={symDockOpen} data-test="hud-symbols" title="Symbol library: browse every symbol set and place symbols on this page"
            onclick={() => (symDockOpen = !symDockOpen)}>🔣 Symbols{symPlaced ? ` · ${symPlaced}` : ''}</button>
    <button type="button" class="hud-btn item-btn" class:on={itemCropping} data-test="hud-crop-item" title="Crop & save a persistent item to your shelf (tag, rotate, link across pages)"
            onclick={() => { itemCropping = !itemCropping; aiCropping = false; placing = false; }}>📌 Crop Item</button>
    <button type="button" class="hud-btn ai" class:on={aiCropping} data-test="hud-crop-ai" title="Drag a crop box (with your rotation & filter) and send it to the assistant chat"
            onclick={() => { aiCropping = !aiCropping; itemCropping = false; placing = false; }}>🤖 Crop to AI</button>
    <button type="button" class="hud-btn ai" data-test="hud-view-ai" title="Send current oriented/filtered view to the assistant chat"
            onclick={() => captureOrientedCropToAi({ x: 0, y: 0, w: 1, h: 1 })}>🤖 Send View</button>
    {#if rotation !== 0 || mirror || flipV || invert || browseFilter !== 'normal' || contrast !== 1}
      <button type="button" class="hud-btn tiny" data-test="hud-reset" title="Reset rotation, mirror, flip and filter" onclick={resetTransforms}>Reset</button>
    {/if}
  </div>
  <div class="popup-host">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
    <div class="popup" bind:this={popupEl} role="dialog" aria-label="Note" tabindex="-1" class:hidden={!popup}
         onkeydown={(e) => { if (e.key === 'Escape') onPopupClose(); }}>
      {#if popup}
        <div class="bubble k-{popup.kind}">
          <div class="pmeta"><b>{popup.author}</b> · {popup.kind} · {when(popup.created_ms)}
            <button type="button" class="px" aria-label="Close note" data-act="close">&times;</button></div>
          {#if editText !== null}
            <textarea bind:value={editText} rows="2" aria-label="Note text" use:autogrow={220}></textarea>
            <div class="pbtns">
              <button type="button" disabled={popupBusy || !editText.trim()} data-act="save">Save</button>
              <button type="button" data-act="cancel">Cancel</button>
            </div>
          {:else}
            <p class="ptext">{popup.body}</p>
            {#if fieldRows(popup.fields, templateFor(palette, popup.body)).length}
              <dl class="pfields">{#each fieldRows(popup.fields, templateFor(palette, popup.body)) as [k, v]}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>
            {/if}
            {#if popup.tags.length}<p class="ptags">{popup.tags.map((t) => '#' + t).join(' ')}</p>{/if}
            <div class="pbtns">
              <button type="button" class="pcopy" data-act="copy">Copy</button>
              <button type="button" data-act="thread">{templateFor(palette, popup.body) ? 'Details, replies' : 'Replies & tags'}</button>
              <button type="button" data-act="preset" title="Add this text to the tag palette">+ Tag</button>
              {#if canEdit}
                <button type="button" data-act="edit">Edit</button>
                <button type="button" class="danger" disabled={popupBusy} data-act="delete">Delete</button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
  {#if itemDraft}
    <div class="imodal-scrim" role="presentation" onclick={() => !itemDraft?.saving && (itemDraft = null)}></div>
    <div class="imodal" role="dialog" aria-modal="true" aria-label="Save cropped item" data-test="save-item-modal">
      <header class="im-head">
        <strong>📌 Save Cropped Item · {pageLabel(detail.page)}</strong>
        <button type="button" class="im-x" aria-label="Cancel" onclick={() => (itemDraft = null)}>&times;</button>
      </header>
      <div class="im-body">
        <div class="im-top">
          {#if itemDraft.thumbnail}
            <img class="im-prev" src={itemDraft.thumbnail} alt="Crop preview" />
          {/if}
          <div class="im-fields">
            <label>Title
              <input type="text" bind:value={itemDraft.title} placeholder="e.g. Nymph held pod" data-test="save-item-title"
                     onkeydown={(e) => e.key === 'Enter' && submitItemDraft()} />
            </label>
            <label>Notes <small>(optional)</small>
              <input type="text" bind:value={itemDraft.notes} placeholder="Short observation…" />
            </label>
          </div>
        </div>

        <div class="im-sec">
          <span class="im-lbl">Tags</span>
          <div class="im-tagrow">
            <input type="text" bind:value={itemDraft.customTag} placeholder="Type tag (e.g. pod) and press Enter…" data-test="save-item-tag-input"
                   onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addDraftCustomTag(); } }} />
            <button type="button" class="im-sm" onclick={addDraftCustomTag}>+ Tag</button>
          </div>
          {#if itemDraft.tags.length}
            <div class="im-chips">
              {#each itemDraft.tags as t}<button type="button" class="im-chip on" onclick={() => toggleDraftTag(t)}>#{t} ✕</button>{/each}
            </div>
          {/if}
          {#if paletteTags.length}
            <div class="im-chips">
              {#each paletteTags.slice(0, 18) as pt (pt)}
                {@const active = itemDraft.tags.some((t) => t.toLowerCase() === pt.toLowerCase())}
                <button type="button" class="im-chip" class:on={active} onclick={() => toggleDraftTag(pt)}>#{pt}</button>
              {/each}
            </div>
          {/if}
        </div>

        <div class="im-sec">
          <span class="im-lbl">Connect now <small>(optional)</small></span>
          <div class="im-lkrow">
            <select bind:value={itemDraft.linkKind} onchange={() => {
              if (!itemDraft) return;
              if (itemDraft.linkKind === 'item') itemDraft.linkKey = allItems[0]?.key ?? '';
              else if (itemDraft.linkKind === 'page') itemDraft.linkKey = pages.find((p) => p.page !== detail.page)?.page ?? pages[0]?.page ?? '';
            }}>
              <option value="">No link yet</option>
              {#if allItems.length}<option value="item">Link to Item</option>{/if}
              <option value="page">Link to Page</option>
            </select>
            {#if itemDraft.linkKind === 'item'}
              <select bind:value={itemDraft.linkKey}>
                {#each allItems as other (other.key)}<option value={other.key}>{other.data.title} ({pageLabel(other.data.page)})</option>{/each}
              </select>
            {:else if itemDraft.linkKind === 'page'}
              <select bind:value={itemDraft.linkKey}>
                {#each pages as pg (pg.page)}<option value={pg.page}>{pg.label}</option>{/each}
              </select>
            {/if}
          </div>
          {#if itemDraft.linkKind}
            <input type="text" bind:value={itemDraft.linkLabel} placeholder="Connection label (e.g. pod vs held object)" />
          {/if}
        </div>

        {#if itemDraft.error}<p class="im-err">{itemDraft.error}</p>{/if}
      </div>
      <footer class="im-foot">
        <button type="button" class="im-sm" onclick={() => (itemDraft = null)}>Cancel</button>
        <button type="button" class="im-primary" disabled={itemDraft.saving} data-test="save-item-submit" onclick={submitItemDraft}>
          {itemDraft.saving ? 'Saving…' : '📌 Save to Shelf'}
        </button>
      </footer>
    </div>
  {/if}

  {#if selectedItem && itemPopupPos}
    <div class="ipop" role="dialog" aria-label={`Item ${selectedItem.data.title}`} data-test="item-connection-popup"
         style:left={`${itemPopupPos.left}px`} style:top={`${itemPopupPos.top}px`}>
      <header class="ip-head">
        <strong>📌 {selectedItem.data.title}</strong>
        <button type="button" class="im-x" aria-label="Close item popup" onclick={() => onSelectItem(null)}>&times;</button>
      </header>
      <div class="ip-top">
        <ItemThumb m={detail.manuscript} item={selectedItem} size={84} />
        <div class="ip-meta">
          <div class="ip-tags">
            {#each selectedItem.data.tags as t}<span class="ip-tag">#{t}</span>{/each}
            <button type="button" class="ip-mini" onclick={() => (popTagOpen = !popTagOpen)}>+ tag</button>
          </div>
          {#if transformSummary(selectedItem.data.transform)}
            <small class="ip-tf">{transformSummary(selectedItem.data.transform)}</small>
          {/if}
          <div class="ip-tfbtns">
            <button type="button" disabled={popBusy} title="Rotate item −90°" onclick={() => quickTransformItem(selectedItem!, { rotation: normalizeRot((selectedItem!.data.transform?.rotation ?? 0) - 90) })}>↺</button>
            <button type="button" disabled={popBusy} title="Rotate item +90°" data-test="ipop-rot90" onclick={() => quickTransformItem(selectedItem!, { rotation: normalizeRot((selectedItem!.data.transform?.rotation ?? 0) + 90) })}>↻ 90°</button>
            <button type="button" disabled={popBusy} class:on={!!selectedItem.data.transform?.invert} title="Invert item" data-test="ipop-invert" onclick={() => quickTransformItem(selectedItem!, { invert: !selectedItem!.data.transform?.invert })}>◑</button>
            <button type="button" title="Compare this item beside its page" onclick={() => onCompare({ kind: 'page', page: selectedItem!.data.page }, { kind: 'item', key: selectedItem!.key })}>◫</button>
          </div>
        </div>
      </div>

      {#if popTagOpen}
        <div class="ip-tagbox">
          <div class="im-tagrow">
            <input type="text" bind:value={popCustomTag} placeholder="Add tag…" onkeydown={(e) => { if (e.key === 'Enter' && popCustomTag.trim()) { quickToggleItemTag(selectedItem!, popCustomTag); popCustomTag = ''; } }} />
            <button type="button" class="im-sm" onclick={() => { if (popCustomTag.trim()) { quickToggleItemTag(selectedItem!, popCustomTag); popCustomTag = ''; } }}>Add</button>
          </div>
          {#if paletteTags.length}
            <div class="im-chips">
              {#each paletteTags.slice(0, 12) as pt (pt)}
                {@const active = selectedItem.data.tags.some((t) => t.toLowerCase() === pt.toLowerCase())}
                <button type="button" class="im-chip" class:on={active} onclick={() => quickToggleItemTag(selectedItem!, pt)}>#{pt}</button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class="ip-conns" data-test="ipop-connections">
        <div class="ip-chead">
          <span>Connections ({selectedItemLinks.length})</span>
          <button type="button" class="ip-mini" data-test="ipop-add-link" onclick={() => {
            popLinkOpen = !popLinkOpen;
            if (popLinkOpen) {
              const other = allItems.find((x) => x.key !== selectedItem!.key);
              if (other) { popLinkKind = 'item'; popLinkKey = other.key; }
              else { popLinkKind = 'page'; popLinkKey = pages.find((p) => p.page !== detail.page)?.page ?? pages[0]?.page ?? ''; }
            }
          }}>{popLinkOpen ? 'Cancel' : '+ Connect'}</button>
        </div>

        {#if popLinkOpen}
          <div class="ip-newlk">
            <div class="im-lkrow">
              <select bind:value={popLinkKind} onchange={() => {
                if (popLinkKind === 'item') popLinkKey = allItems.find((x) => x.key !== selectedItem!.key)?.key ?? '';
                else popLinkKey = pages.find((p) => p.page !== detail.page)?.page ?? pages[0]?.page ?? '';
              }}>
                <option value="item">Item</option>
                <option value="page">Page</option>
              </select>
              <select bind:value={popLinkKey}>
                {#if popLinkKind === 'item'}
                  {#each allItems.filter((x) => x.key !== selectedItem!.key) as other (other.key)}
                    <option value={other.key}>{other.data.title} ({pageLabel(other.data.page)})</option>
                  {/each}
                {:else}
                  {#each pages as pg (pg.page)}<option value={pg.page}>{pg.label}</option>{/each}
                {/if}
              </select>
            </div>
            <div class="im-tagrow">
              <input type="text" bind:value={popLinkLabel} placeholder="Label (e.g. pod vs held object)" onkeydown={(e) => e.key === 'Enter' && submitPopLink(selectedItem!)} />
              <button type="button" class="im-primary sm" disabled={popBusy || !popLinkKey} onclick={() => submitPopLink(selectedItem!)}>Link</button>
            </div>
          </div>
        {/if}

        {#if selectedItemLinks.length === 0}
          <p class="ip-empty">No connections yet. Click <b>+ Connect</b> to link another item or folio.</p>
        {:else}
          <ul class="ip-list">
            {#each selectedItemLinks as lk (lk.key)}
              <li data-test={`ipop-link-${lk.key}`}>
                <div class="ip-lkrow">
                  {#if lk.otherKind === 'item' && lk.otherItem}
                    <ItemThumb m={detail.manuscript} item={lk.otherItem} size={42} />
                    <div class="ip-lkinfo">
                      <span class="ip-lklbl">{lk.direction === 'out' ? '→' : '←'} {lk.label || 'connected'}</span>
                      <b>{lk.otherItem.data.title}</b>
                      <small>{pageLabel(lk.otherItem.data.page)}</small>
                    </div>
                  {:else}
                    <div class="ip-lkinfo">
                      <span class="ip-lklbl">{lk.direction === 'out' ? '→' : '←'} {lk.label || 'connected'}</span>
                      <b>Page {pageLabel(lk.otherKey)}</b>
                    </div>
                  {/if}
                  <button type="button" class="im-x sm" title="Remove link" onclick={() => onDeleteLink(lk.key)}>&times;</button>
                </div>
                <div class="ip-lkacts">
                  {#if lk.otherKind === 'item' && lk.otherItem}
                    <button type="button" class="im-primary xs" onclick={() => onCompare({ kind: 'item', key: selectedItem!.key }, { kind: 'item', key: lk.otherKey })}>◫ Items</button>
                    <button type="button" class="im-sm xs" onclick={() => onCompare({ kind: 'page', page: selectedItem!.data.page }, { kind: 'page', page: lk.otherItem!.data.page })}>◫ Pages</button>
                    <button type="button" class="im-sm xs" onclick={() => onGoPage(lk.otherItem!.data.page, lk.otherItem!.data.box)}>↗ {pageLabel(lk.otherItem.data.page)}</button>
                  {:else}
                    <button type="button" class="im-primary xs" onclick={() => onCompare({ kind: 'item', key: selectedItem!.key }, { kind: 'page', page: lk.otherKey })}>◫ Side-by-side</button>
                    <button type="button" class="im-sm xs" onclick={() => onGoPage(lk.otherKey, null)}>↗ {pageLabel(lk.otherKey)}</button>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </div>
  {/if}

  <div class="zoom" role="group" aria-label="Zoom">
    <button type="button" aria-label="Zoom in" onclick={() => zoomBy(1.6)}>+</button>
    <button type="button" aria-label="Zoom out" onclick={() => zoomBy(1 / 1.6)}>&minus;</button>
    <button type="button" aria-label="Fit page to screen" onclick={home}>&#x2B1C;</button>
  </div>
</div>

<style>
  .wrap { position: relative; width: 100%; height: 100%; min-height: 0; }
  .osd { position: absolute; inset: 0; background: #0c0a08; touch-action: none; }
  .hint {
    position: absolute; left: 50%; bottom: 16px; transform: translateX(-50%); margin: 0; padding: 8px 14px;
    background: rgba(12, 10, 8, 0.85); color: var(--text); border-radius: 999px; font-size: 0.85rem;
    pointer-events: none; max-width: calc(100% - 100px); text-align: center;
  }
  .zoom { position: absolute; right: 12px; top: 12px; display: grid; gap: 8px; }
  .cropper { position: absolute; inset: 0; z-index: 3; cursor: crosshair; touch-action: none; }
  .cropbox { position: absolute; border: 2px dashed var(--accent); background: rgba(232, 176, 75, 0.15); pointer-events: none; }
  .sym-draw-layer { position: absolute; inset: 0; width: 100%; height: 100%; z-index: 6; pointer-events: none; }
  .sym-draw-layer.active { pointer-events: all; cursor: crosshair; touch-action: none; }
  .sym-ovl-item { position: absolute; z-index: 7; transform: translate(-50%, -50%); border: 2px dashed var(--accent); border-radius: 10px; background: rgba(251, 246, 233, 0.18); cursor: move; touch-action: none; user-select: none; display: grid; place-items: center; box-sizing: border-box; }
  .sym-ovl-item img { width: 100%; height: 100%; object-fit: contain; pointer-events: none; }
  .sym-corner { position: absolute; right: -12px; bottom: -12px; width: 28px; height: 28px; border-radius: 50%; background: var(--accent); color: #17120b; font-weight: 700; font-size: 0.85rem; display: grid; place-items: center; cursor: nwse-resize; box-shadow: 0 2px 8px rgba(0,0,0,0.5); }
  .sym-ovl-bar { position: absolute; left: 50%; top: 10px; transform: translateX(-50%); z-index: 8; display: flex; align-items: center; gap: 6px; flex-wrap: wrap; max-width: calc(100% - 20px); background: rgba(26, 22, 18, 0.94); color: var(--text); border: 1px solid var(--accent); border-radius: 14px; padding: 6px 10px; box-shadow: 0 6px 20px rgba(0,0,0,0.6); }
  .sym-title { font-size: 0.8rem; max-width: 140px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sym-ovl-bar button, .sym-back { min-height: 36px; min-width: 36px; padding: 0 8px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.82rem; cursor: pointer; text-decoration: none; display: inline-flex; align-items: center; justify-content: center; }
  .sym-ovl-bar button.on { background: var(--accent); color: #17120b; border-color: var(--accent); font-weight: 700; }
  .sym-ovl-bar input[type='range'] { width: 72px; accent-color: var(--accent); }
  .viewer-hud {
    position: absolute; left: 50%; bottom: max(12px, env(safe-area-inset-bottom)); transform: translateX(-50%);
    z-index: 9; display: flex; align-items: center; gap: 5px; flex-wrap: wrap; justify-content: center;
    max-width: calc(100% - 140px); padding: 6px 10px; border-radius: 18px;
    background: rgba(20, 16, 12, 0.88); backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
    border: 1px solid rgba(232, 176, 75, 0.45); box-shadow: 0 8px 28px rgba(0, 0, 0, 0.65);
  }
  .hud-btn, .hud-sel {
    min-height: 36px; padding: 0 10px; border-radius: 10px; border: 1px solid var(--line);
    background: rgba(38, 32, 25, 0.92); color: var(--text); font: 600 0.78rem system-ui, sans-serif;
    cursor: pointer; white-space: nowrap; transition: border-color 0.12s, background-color 0.12s;
  }
  .hud-btn:hover, .hud-sel:hover { border-color: var(--accent); }
  .hud-btn.on { background: var(--accent); color: #17120b; border-color: var(--accent); font-weight: 700; }
  .hud-btn.ai { border-color: var(--agent, #46d6c8); color: var(--agent, #46d6c8); }
  .hud-btn.ai.on, .hud-btn.ai:hover { background: var(--agent, #46d6c8); color: #111; }
  .hud-btn.item-btn { border-color: var(--accent); color: var(--accent); }
  .hud-btn.item-btn.on, .hud-btn.item-btn:hover { background: var(--accent); color: #17120b; }
  .hud-btn.tiny { padding: 0 7px; min-width: 34px; font-size: 0.74rem; }
  .hud-sel { max-width: 175px; text-overflow: ellipsis; }
  .hud-range { width: 90px; accent-color: var(--accent); }
  .hud-sep { width: 1px; height: 22px; background: var(--line); margin: 0 2px; }
  @media (max-width: 640px) {
    .viewer-hud {
      left: 6px; right: 6px; bottom: max(50px, calc(46px + env(safe-area-inset-bottom)));
      transform: none; max-width: none; flex-wrap: nowrap; justify-content: flex-start;
      overflow-x: auto; scrollbar-width: none; padding: 5px 7px; border-radius: 14px;
    }
    .viewer-hud::-webkit-scrollbar { display: none; }
    .hud-btn, .hud-sel { min-height: 32px; padding: 0 8px; font-size: 0.74rem; flex: none; }
    .zoom { right: 8px; top: 8px; gap: 5px; }
    .zoom button { width: 38px; height: 38px; font-size: 1.15rem; border-radius: 10px; }
  }

  /* Save-Item Modal & On-Page Connection Popup */
  .imodal-scrim { position: fixed; inset: 0; z-index: 44; background: rgba(0, 0, 0, 0.55); }
  .imodal {
    position: fixed; z-index: 45; left: 50%; top: 50%; transform: translate(-50%, -50%);
    width: min(460px, calc(100vw - 20px)); max-height: 86dvh; display: flex; flex-direction: column;
    background: var(--panel); color: var(--text); border: 1px solid var(--accent); border-radius: 14px;
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.72); overflow: hidden;
  }
  .im-head { display: flex; align-items: center; justify-content: space-between; padding: 8px 10px 8px 14px; border-bottom: 1px solid var(--line); font-size: 0.92rem; }
  .im-x { width: 32px; height: 32px; border: 0; background: none; color: var(--text); font-size: 1.35rem; cursor: pointer; flex: none; }
  .im-x.sm { width: 24px; height: 24px; font-size: 1rem; color: var(--muted); }
  .im-body { padding: 10px 14px; overflow-y: auto; display: grid; gap: 10px; }
  .im-top { display: flex; gap: 10px; align-items: start; }
  .im-prev { width: 96px; height: 96px; object-fit: contain; background: #14100c; border: 1px solid var(--line); border-radius: 8px; flex: none; }
  .im-fields { flex: 1; min-width: 0; display: grid; gap: 6px; }
  .im-fields label, .im-sec { display: grid; gap: 4px; font-size: 0.8rem; color: var(--muted); }
  .im-fields input, .im-sec input, .im-sec select {
    min-height: 34px; padding: 4px 8px; border-radius: 8px; border: 1px solid var(--line);
    background: var(--bg); color: var(--text); font: inherit; font-size: 0.85rem; width: 100%; box-sizing: border-box;
  }
  .im-lbl { font-weight: 700; color: var(--text); font-size: 0.8rem; }
  .im-tagrow, .im-lkrow { display: flex; gap: 5px; min-width: 0; }
  .im-tagrow input { flex: 1; min-width: 0; }
  .im-lkrow select:first-child { flex: 0 0 110px; }
  .im-lkrow select:last-child { flex: 1; min-width: 0; }
  .im-chips { display: flex; flex-wrap: wrap; gap: 4px; max-height: 82px; overflow-y: auto; }
  .im-chip { min-height: 26px; padding: 0 8px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.74rem system-ui, sans-serif; cursor: pointer; }
  .im-chip.on { background: var(--accent); color: #17120b; border-color: var(--accent); }
  .im-err { margin: 0; padding: 6px 8px; border-radius: 8px; background: #4a1d17; color: #ffd6cf; font-size: 0.8rem; }
  .im-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 8px 14px; border-top: 1px solid var(--line); background: var(--panel-2); }
  .im-sm { min-height: 34px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.8rem system-ui, sans-serif; cursor: pointer; white-space: nowrap; }
  .im-sm.xs { min-height: 26px; padding: 0 7px; font-size: 0.73rem; }
  .im-primary { min-height: 36px; padding: 0 14px; border-radius: 8px; border: 0; background: var(--accent); color: #17120b; font: 700 0.84rem system-ui, sans-serif; cursor: pointer; white-space: nowrap; }
  .im-primary.sm { min-height: 32px; padding: 0 10px; font-size: 0.8rem; }
  .im-primary.xs { min-height: 26px; padding: 0 8px; font-size: 0.73rem; }

  .ipop {
    position: absolute; z-index: 16; width: min(340px, calc(100% - 20px)); max-height: min(440px, calc(100% - 80px));
    display: flex; flex-direction: column; background: rgba(24, 20, 16, 0.97); color: var(--text);
    border: 2px solid #46d6c8; border-radius: 13px; box-shadow: 0 12px 36px rgba(0, 0, 0, 0.75); overflow: hidden;
  }
  .ip-head { display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 6px 8px 6px 11px; background: var(--panel-2); border-bottom: 1px solid var(--line); font-size: 0.88rem; }
  .ip-head strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ip-top { display: flex; gap: 9px; padding: 8px 10px; border-bottom: 1px solid var(--line); }
  .ip-meta { flex: 1; min-width: 0; display: grid; gap: 5px; align-content: start; }
  .ip-tags { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .ip-tag { font-size: 0.72rem; padding: 1px 6px; border-radius: 999px; background: rgba(70, 214, 200, 0.18); color: #9ff3ea; border: 1px solid rgba(70, 214, 200, 0.4); }
  .ip-mini { min-height: 24px; padding: 0 7px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.7rem system-ui, sans-serif; cursor: pointer; }
  .ip-tf { color: var(--accent); font-size: 0.73rem; font-weight: 600; }
  .ip-tfbtns { display: flex; gap: 4px; flex-wrap: wrap; }
  .ip-tfbtns button { min-height: 28px; padding: 0 8px; border-radius: 7px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: 600 0.75rem system-ui, sans-serif; cursor: pointer; }
  .ip-tfbtns button.on { background: var(--accent); color: #17120b; border-color: var(--accent); }
  .ip-tagbox { padding: 7px 10px; border-bottom: 1px solid var(--line); display: grid; gap: 5px; }
  .ip-conns { padding: 8px 10px; overflow-y: auto; display: grid; gap: 6px; min-height: 0; }
  .ip-chead { display: flex; align-items: center; justify-content: space-between; font-size: 0.78rem; font-weight: 700; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }
  .ip-newlk { display: grid; gap: 5px; padding: 6px; background: var(--bg); border: 1px solid var(--line); border-radius: 8px; }
  .ip-newlk select, .ip-newlk input { min-height: 30px; padding: 2px 6px; border-radius: 6px; border: 1px solid var(--line); background: var(--panel); color: var(--text); font: inherit; font-size: 0.78rem; }
  .ip-empty { margin: 0; font-size: 0.78rem; color: var(--muted); }
  .ip-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .ip-list li { background: var(--panel-2); border: 1px solid var(--line); border-radius: 9px; padding: 6px; display: grid; gap: 5px; }
  .ip-lkrow { display: flex; align-items: center; gap: 7px; min-width: 0; }
  .ip-lkinfo { flex: 1; min-width: 0; display: grid; font-size: 0.78rem; }
  .ip-lklbl { color: var(--accent); font-weight: 700; font-size: 0.74rem; }
  .ip-lkinfo b { overflow-wrap: anywhere; }
  .ip-lkinfo small { color: var(--muted); font-size: 0.71rem; }
  .ip-lkacts { display: flex; flex-wrap: wrap; gap: 4px; }
  .loupe-lens {
    position: absolute; z-index: 11; width: 220px; height: 220px; transform: translate(-50%, -50%);
    border-radius: 50%; border: 3px solid var(--accent); box-shadow: 0 10px 32px rgba(0, 0, 0, 0.75), 0 0 0 2px #000;
    pointer-events: none; overflow: hidden; background: #14100c;
  }
  .loupe-lens canvas { width: 100%; height: 100%; display: block; }
  .loupe-badge {
    position: absolute; left: 50%; bottom: 8px; transform: translateX(-50%);
    background: rgba(18, 14, 10, 0.92); color: var(--accent); border: 1px solid var(--line);
    border-radius: 999px; padding: 2px 8px; font: 700 0.68rem ui-monospace, monospace; white-space: nowrap;
  }
  .spatial-cone-svg { position: absolute; inset: 0; width: 100%; height: 100%; z-index: 5; pointer-events: none; }
  .spatial-card {
    position: absolute; left: 50%; top: 12px; transform: translateX(-50%); z-index: 8;
    background: rgba(18, 22, 24, 0.92); color: #e8f7f5; border: 1px solid #46d6c8; border-radius: 12px;
    padding: 6px 12px; display: grid; gap: 2px; max-width: min(560px, calc(100% - 120px)); pointer-events: none;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.55); font-size: 0.78rem;
  }
  .spatial-card small { color: #a7dbd6; overflow-wrap: anywhere; }
  .hint.placing { background: var(--accent); color: #17120b; font-weight: 700; top: 12px; bottom: auto; pointer-events: none; }
  .popup-host { display: none; }
  .popup { padding-bottom: 22px; pointer-events: auto; cursor: auto; }
  .popup.hidden { display: none; }
  .bubble { width: min(300px, 70vw); background: #fbf6e9; color: #1d150b; border-radius: 12px; padding: 8px 10px; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.6); position: relative; border: 2px solid var(--human); }
  .bubble::after { content: ''; position: absolute; left: 50%; bottom: -10px; margin-left: -8px; border: 8px solid transparent; border-top-color: #fbf6e9; border-bottom: 0; }
  .pmeta { font-size: 0.75rem; color: #5b4c34; display: flex; align-items: center; gap: 4px; }
  .px { margin-left: auto; width: 32px; height: 32px; border: 0; background: none; font-size: 1.3rem; cursor: pointer; color: #1d150b; }
  .ptext { margin: 4px 0; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 40vh; overflow-y: auto; font-size: 0.95rem; }
  .pfields { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 1px 8px; margin: 4px 0; font-size: 0.82rem; }
  .pfields dt { color: #5b4c34; }
  .pfields dd { margin: 0; overflow-wrap: anywhere; }
  .ptags { margin: 0; font-size: 0.75rem; color: #5b4c34; }
  .pbtns { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 6px; }
  .pbtns button { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid #c9b88f; background: #fff; color: #1d150b; cursor: pointer; font-size: 0.82rem; }
  .pbtns .danger { color: #9b2414; }
  .pbtns .pcopy { background: var(--accent); border-color: var(--accent); font-weight: 700; }
  .bubble textarea { width: 100%; box-sizing: border-box; font: inherit; border-radius: 8px; border: 1px solid #c9b88f; padding: 6px; }
  .zoom button {
    width: 48px; height: 48px; border-radius: 12px; border: 1px solid var(--line); background: var(--panel);
    color: var(--text); font-size: 1.4rem; cursor: pointer;
  }
  .zoom button:hover { background: var(--panel-2); }
  .zoom button:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  :global(.pulse) {
    border: 3px solid var(--focus); border-radius: 8px; pointer-events: none;
    box-shadow: 0 0 0 2px #000, 0 0 18px 4px var(--focus); animation: pulse 1.1s ease-in-out 3;
  }
  :global(.text-line) { container-type: size; display: flex; align-items: center; background: rgba(250, 243, 225, 0.92); color: #1d150b; border: 1px solid rgba(120, 90, 30, 0.6); border-radius: 3px; overflow: hidden; cursor: pointer; }
  :global(.text-line span) { font-size: 78cqh; line-height: 1; white-space: nowrap; padding: 0 0.2em; }
  :global(.text-line.flagged) { border-style: dashed; border-color: #b07a00; }
  :global(.text-line .g-miss) { font: 700 0.7em/1.3 system-ui, sans-serif; font-style: normal; color: #7a1f1f; background: #fbe4e0; border: 1px solid #a33; border-radius: 2px; padding: 0 0.15em; }
  :global(.text-line .g-bor) { font-style: normal; color: #b0620a; background: rgba(214, 140, 30, 0.3); border-radius: 2px; }
  :global(.text-line .g-ok) { font-style: normal; }
  :global(.text-line .g-missed) { font-style: normal; background: rgba(40, 140, 255, 0.35); box-shadow: inset 0 -0.12em 0 #1f7ae0; border-radius: 2px; }
  :global(.text-line .g-noink) { font-style: normal; text-decoration: line-through 2px #b03ad6; }
  :global(.text-line .g-disagree) { font-style: normal; box-shadow: inset 0 -0.12em 0 #d6762a; }
  :global(.text-line .g-flag) { font-style: normal; box-shadow: inset 0 -0.1em 0 #888; }
  :global(.text-line .g-low) { font-style: normal; opacity: 0.45; text-decoration: underline wavy #a33; text-underline-offset: 0.1em; }
  :global(.text-line.on) { background: rgba(255, 224, 138, 0.95); box-shadow: 0 0 0 2px #b07a00; }
  @keyframes pulse { 0%, 100% { opacity: 1; transform: scale(1); } 50% { opacity: 0.35; transform: scale(1.12); } }
  @media (prefers-reduced-motion: reduce) { :global(.pulse) { animation: none; } }
</style>
