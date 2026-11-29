<script lang="ts">
  import { api, ApiError } from '../lib/api';
  import {
    CANVAS, addSlot, baseSize, compositionSvg, emptyTerm, lastStage, removeSlot, restack, slugKey, snap, stageOrder, svgUrl, termLayer, transform,
    type Composition, type Crop, type Equation, type Op, type SymbolItem, type SymbolSet, type Term,
  } from '../lib/lab';
  import type { Years } from '../lib/years';

  let { m, sets, items, thumbs, years, crop, comps, onAsk, eqKey = null, onOpenEq = () => {}, narrow = false, short = false, onPickSlot = () => {} }: {
    m: string; sets: SymbolSet[]; items: Map<string, SymbolItem>; thumbs: Map<string, string>;
    years: Map<string, Years | null>; crop: Crop | null; comps: { key: string; data: Composition }[];
    onAsk: (key: string) => void;
    /** Equation named in the URL (#/m/<m>/lab/eq:<key>). */
    eqKey?: string | null;
    onOpenEq?: (key: string | null) => void;
    /** Phone (cover screen): terms stacked top to bottom, swipe sideways to move between them. */
    narrow?: boolean;
    /** Wide but short (phone turned sideways, tabletop): small slots, small previews first. */
    short?: boolean;
    /** A slot was tapped: the host shows the symbol browser. */
    onPickSlot?: () => void;
  } = $props();

  const blank = (): Equation => ({ name: '', notes: '', left: [emptyTerm(), emptyTerm()], ops: ['+'], result: emptyTerm(), overlay_opacity: 0.5 });
  let eq = $state<Equation>(blank());
  let key = $state<string | null>(null);
  let saved = $state<{ key: string; name: string; data: Equation }[]>([]);
  let active = $state<number | 'result'>(0);
  let editing = $state<number | 'result' | null>(null);
  let overlay = $state(false);
  let selectedTerm = $state<number | null>(null);
  let sumSvg: SVGSVGElement | undefined = $state();
  let frozenBox: string | null = $state(null);   // keep the zoom still while dragging

  let status = $state<string | null>(null);
  let error = $state<string | null>(null);
  let savedJson = $state(JSON.stringify(blank()));
  const dirty = $derived(JSON.stringify(eq) !== savedJson);
  const saveState = $derived(key && !dirty ? { cls: 'ok', text: 'Saved ✓' } : key ? { cls: 'warn', text: 'Unsaved changes · kept on this device' }
    : dirty ? { cls: 'warn', text: 'Draft on this device' } : null);
  const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

  const term = (s: number | 'result') => (s === 'result' ? eq.result ?? emptyTerm() : eq.left[s]);
  function setTerm(s: number | 'result', t: Term) {
    if (s === 'result') eq = { ...eq, result: t };
    else eq = { ...eq, left: eq.left.map((x, i) => (i === s ? t : x)) };
  }
  const slots = $derived([...eq.left.keys()] as (number | 'result')[]);
  const nextEmpty = () => (slots.find((s) => term(s).kind === 'empty') ?? (eq.result?.kind === 'empty' ? 'result' : null));

  /** Fill the active slot with a symbol (palette tap or drop). Parts with anchors snap onto the term before. */
  export function fill(symbolKey: string, slot: number | 'result' = active) {
    let t: Term = { ...emptyTerm(), kind: 'symbol', ref: symbolKey };
    if (typeof slot === 'number' && slot > 0) {
      const prev = eq.left[slot - 1];
      if (prev.kind === 'symbol' && prev.ref && items.get(prev.ref)?.anchors.length && items.get(symbolKey)?.anchors.length) {
        const d = snap([termLayer(prev, prev.ref), termLayer(t, symbolKey)], 1, items, 120);
        if (d) t = { ...t, dx: d.dx, dy: d.dy };
      }
    }
    setTerm(slot, t);
    const n = nextEmpty();
    if (n !== null) active = n;
  }
  function useCrop(s: number | 'result') { if (crop) setTerm(s, { ...emptyTerm(), kind: 'crop', crop: { ...crop } }); }
  function useComp(s: number | 'result', k: string) { if (k) setTerm(s, { ...emptyTerm(), kind: 'composition', ref: k }); }
  const flipOp = (i: number) => { eq = { ...eq, ops: eq.ops.map((o, j) => (j === i ? (o === '+' ? '→' : '+') : o)) as Op[] }; };

  // ---- page images for crop terms
  let pageImgs = $state<Record<string, { url: string; w: number; h: number }>>({});
  $effect(() => {
    for (const t of [...eq.left, eq.result]) {
      const p = t?.kind === 'crop' ? t.crop?.page : null;
      if (!p || pageImgs[p]) continue;
      const tiles = `/iiif/${encodeURIComponent(m)}/${encodeURIComponent(p)}`;
      Promise.all([api.page(m, p), api.info(tiles)]).then(([d, info]) => {
        const w = Math.max(...(info.sizes ?? []).map((s) => s.width));
        if (Number.isFinite(w)) pageImgs = { ...pageImgs, [p]: { url: `${tiles}/full/${w},/0/default.jpg`, w: d.image.width, h: d.image.height } };
      }).catch(() => {});
    }
  });
  const compSvgs = $derived(new Map(comps.map((c) => [c.key, compositionSvg(c.data.layers, items)])));

  /** SVG markup of one term drawn in the CANVAS frame (also used for export). */
  function termMarkup(t: Term): string {
    const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;');
    if (t.kind === 'crop' && t.crop) {
      const img = pageImgs[t.crop.page];
      if (!img) return '';
      const c = t.crop, vb = `${c.x * img.w} ${c.y * img.h} ${c.w * img.w} ${c.h * img.h}`;
      return `<g opacity="${t.opacity}" transform="translate(${t.dx} ${t.dy})"><svg x="100" y="100" width="${CANVAS - 200}" height="${CANVAS - 200}" viewBox="${vb}"><image href="${esc(img.url)}" width="${img.w}" height="${img.h}"/></svg></g>`;
    }
    const svg = t.kind === 'symbol' && t.ref ? items.get(t.ref)?.svg : t.kind === 'composition' && t.ref ? compSvgs.get(t.ref) : null;
    if (!svg) return '';
    const s = baseSize(svg);
    const k = t.kind === 'symbol' ? 1 : 3;   // compositions are already cut to their content: draw them larger
    return `<g transform="${transform(termLayer(t, t.ref ?? ''))}" opacity="${t.opacity}"><image href="${esc(svgUrl(svg))}" x="${-s.w * k / 2}" y="${-s.h * k / 2}" width="${s.w * k}" height="${s.h * k}"/></g>`;
  }
  /** Canvas-unit box a term covers: symbols with an ink box use it (shared-frame glyphs are small in their frame). */
  function termBox(t: Term): [number, number, number, number] | null {
    if (t.kind === 'empty') return null;
    if (t.kind === 'symbol' && t.ref) {
      const it = items.get(t.ref);
      if (!it) return null;
      const sz = baseSize(it.svg), vb = /viewBox\s*=\s*["']\s*([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)[\s,]+([-\d.eE]+)/.exec(it.svg);
      const f = it.bbox && vb ? [(it.bbox[0] - +vb[1]) / +vb[3], (it.bbox[1] - +vb[2]) / +vb[4], (it.bbox[2] - +vb[1]) / +vb[3], (it.bbox[3] - +vb[2]) / +vb[4]] : [0, 0, 1, 1];
      const r = Math.max(sz.w, sz.h) * t.scale;   // generous for rotation
      const cx = CANVAS / 2 + t.dx, cy = CANVAS / 2 + t.dy;
      if (t.rotation % 360 !== 0) return [cx - r, cy - r, cx + r, cy + r];
      const xs = [f[0], f[2]].map((v) => (t.flip_x ? 0.5 - v : v - 0.5) * sz.w * t.scale + cx);
      const ys = [f[1], f[3]].map((v) => (t.flip_y ? 0.5 - v : v - 0.5) * sz.h * t.scale + cy);
      return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
    }
    return [0, 0, CANVAS, CANVAS];
  }
  /** A square viewBox around the given terms (whole frame when there is nothing). */
  function fit(ts: Term[]): string {
    const bs = ts.map(termBox).filter((b): b is [number, number, number, number] => !!b);
    if (!bs.length) return `0 0 ${CANVAS} ${CANVAS}`;
    const x0 = Math.min(...bs.map((b) => b[0])), y0 = Math.min(...bs.map((b) => b[1])), x1 = Math.max(...bs.map((b) => b[2])), y1 = Math.max(...bs.map((b) => b[3]));
    const side = Math.max(x1 - x0, y1 - y0, 40) * 1.25, cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
    return [cx - side / 2, cy - side / 2, side, side].map((v) => Math.round(v)).join(' ');
  }
  const stage = $derived(stageOrder(eq));
  const sumMarkup = $derived(stage.map((i) => termMarkup(eq.left[i])).join(''));
  const resultMarkup = $derived(eq.result ? termMarkup(eq.result) : '');
  const liveBox = $derived(fit([...stage.map((i) => eq.left[i]), ...(overlay && eq.result ? [eq.result] : [])]));
  const sumBox = $derived(frozenBox ?? liveBox);
  const resultBox = $derived(fit(eq.result ? [eq.result] : []));

  // ---- labels under a slot
  function about(t: Term): { title: string; sub: string; src: string | null } {
    if (t.kind === 'symbol' && t.ref) {
      const it = items.get(t.ref);
      const set = sets.find((s) => s.id === t.ref!.split(':')[0])?.name ?? '';
      const y = years.get(t.ref);
      return { title: it?.name ?? t.ref, sub: [set, y?.label].filter(Boolean).join(' · '), src: it?.source ?? null };
    }
    if (t.kind === 'composition') return { title: comps.find((c) => c.key === t.ref)?.data.name ?? t.ref ?? '', sub: 'composition', src: null };
    if (t.kind === 'crop' && t.crop) return { title: `crop of ${t.crop.page}`, sub: 'from the page', src: null };
    return { title: 'empty', sub: 'tap, then pick a symbol', src: null };
  }

  // ---- file
  async function loadSaved() { saved = (await api.equations(m).catch(() => [])).map((r) => ({ key: r.key, name: r.data.name, data: r.data })); }
  const fixTerm = (t: Term | null | undefined): Term => ({ ...emptyTerm(), ...(t ?? {}) });
  function load(data: Equation, k: string | null) {
    eq = { ...blank(), ...data, left: data.left.map(fixTerm), result: fixTerm(data.result) };
    key = k; overlay = false; active = 0; selectedTerm = null; editing = null;
    savedJson = JSON.stringify(eq);
  }
  // Open the equation the URL names; with none, bring back the unsaved draft.
  let draftKey = $derived(`ws-eq-draft:${m}`);
  let restored = false;
  $effect(() => {
    const k = eqKey;
    const first = !restored;   // the draft comes back only when the Lab opens, not after Clear
    restored = true;
    loadSaved().then(() => {
      const s = k ? saved.find((x) => x.key === k) : null;
      if (s) { load(s.data, s.key); }
      if (s && first) {   // unsaved changes to this equation made on this device come back too
        try { const d = JSON.parse(localStorage.getItem(draftKey) ?? 'null'); if (d?.eq?.left && d.key === s.key && JSON.stringify(d.eq) !== savedJson) { eq = d.eq; status = 'Restored unsaved changes from this device.'; } } catch { /* none */ }
      }
      if (s) return;
      if (k) error = `No saved equation "${k}".`;
      if (first && !k) {
        try { const d = JSON.parse(localStorage.getItem(draftKey) ?? 'null'); if (d?.eq?.left && !d.key) { load(d.eq, null); savedJson = JSON.stringify(blank()); status = 'Restored your unsaved draft.'; } } catch { /* none */ }
      }
    });
  });
  // Autosave a draft on every change, so nothing is lost on reload.
  $effect(() => {
    const snapshot = JSON.stringify({ eq, key });
    const t = setTimeout(() => { try { localStorage.setItem(draftKey, snapshot); } catch { /* no storage */ } }, 300);
    return () => clearTimeout(t);
  });
  function open(k: string) {
    const s = saved.find((x) => x.key === k);
    if (!s) { load(blank(), null); onOpenEq(null); return; }
    load(s.data, s.key); onOpenEq(s.key);
  }
  /** Each term with readable copies of what it is: name, set and date (plus the ref and transform). */
  const described = (t: Term): Term => {
    if (t.kind === 'empty') return t;
    const a = about(t);
    const date = t.kind === 'symbol' && t.ref ? items.get(t.ref)?.tags.find((x) => x.startsWith('date:'))?.slice(5).trim() ?? null : null;
    const setName = t.kind === 'symbol' && t.ref ? sets.find((s) => s.id === t.ref!.split(':')[0])?.name ?? null : t.kind === 'crop' ? `page ${t.crop?.page}` : 'composition';
    return { ...t, label: a.title, set_name: setName, date: date ?? (t.ref ? years.get(t.ref)?.label ?? null : null) };
  };
  const payload = (): Equation => ({ ...eq, left: eq.left.map(described), result: eq.result && eq.result.kind !== 'empty' ? described(eq.result) : null });
  async function save(asNew = false) {
    error = null; status = null;
    if (!eq.name.trim()) { error = 'Give the equation a name first.'; return; }
    const k = !asNew && key ? key : slugKey(eq.name, saved.map((s) => s.key));
    try {
      const r = await api.putEquation(m, k, payload());
      key = k; savedJson = JSON.stringify(eq); status = `Saved ✓ ${eq.name} (version ${r.version})`;
      await loadSaved();
      onOpenEq(k);
    } catch (e) { error = navigator.onLine === false ? 'Offline: the equation is kept on this device; save again when you are back.' : errText(e); }
  }

  // ---- slots: tap to pick, swipe sideways (phone) to step between them
  const order = $derived([...slots, 'result'] as (number | 'result')[]);
  function pick(s: number | 'result') { active = s; onPickSlot(); }
  function step(d: number) {
    const i = order.indexOf(active);
    const n = order[Math.min(order.length - 1, Math.max(0, i + d))];
    active = n;
    if (editing !== null) editing = term(n).kind === 'empty' ? editing : n;
    listEl?.querySelector(`[data-slot="${n}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'smooth' });
  }
  let listEl: HTMLElement | undefined = $state();
  let swipe: { x: number; y: number; id: number } | null = null;
  function swipeDown(e: PointerEvent) { if (e.pointerType !== 'mouse') swipe = { x: e.clientX, y: e.clientY, id: e.pointerId }; }
  function swipeUp(e: PointerEvent) {
    const s0 = swipe;
    swipe = null;
    if (!s0 || s0.id !== e.pointerId) return;
    const dx = e.clientX - s0.x, dy = e.clientY - s0.y;
    if (Math.abs(dx) > 56 && Math.abs(dx) > 2 * Math.abs(dy)) step(dx < 0 ? 1 : -1);
  }

  // ---- direct manipulation in the preview: drag a term, arrow keys nudge, PageUp/Down restack
  let dragging: { i: number; x: number; y: number; dx: number; dy: number } | null = null;
  function toSvg(cx: number, cy: number) {
    const ctm = sumSvg?.getScreenCTM();
    if (!ctm) return { x: cx, y: cy };
    const p = new DOMPoint(cx, cy).matrixTransform(ctm.inverse());
    return { x: p.x, y: p.y };
  }
  function termDown(e: PointerEvent, i: number) {
    e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    selectedTerm = i; frozenBox = sumBox;
    const p = toSvg(e.clientX, e.clientY);
    dragging = { i, x: p.x, y: p.y, dx: eq.left[i].dx, dy: eq.left[i].dy };
  }
  function termMove(e: PointerEvent) {
    if (!dragging) return;
    const p = toSvg(e.clientX, e.clientY), d = dragging;
    eq = { ...eq, left: eq.left.map((t, j) => (j === d.i ? { ...t, dx: Math.round(d.dx + p.x - d.x), dy: Math.round(d.dy + p.y - d.y) } : t)) };
  }
  function termUp() { dragging = null; frozenBox = null; }
  function nudge(i: number, ddx: number, ddy: number) { eq = { ...eq, left: eq.left.map((t, j) => (j === i ? { ...t, dx: t.dx + ddx, dy: t.dy + ddy } : t)) }; }
  function stack(i: number, dir: 'up' | 'down' | 'front' | 'back') { eq = restack(eq, i, dir); }
  function previewKey(e: KeyboardEvent) {
    if (selectedTerm === null) return;
    const step = e.shiftKey ? 25 : 5;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
    if (moves[e.key]) { e.preventDefault(); nudge(selectedTerm, ...moves[e.key]); }
    else if (e.key === 'PageUp') { e.preventDefault(); stack(selectedTerm, 'up'); }
    else if (e.key === 'PageDown') { e.preventDefault(); stack(selectedTerm, 'down'); }
    else if (e.key === 'Escape') selectedTerm = null;
  }
  function exportSvgText(): string {
    const W = 2 * CANVAS + 300;
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${CANVAS}"><rect width="${W}" height="${CANVAS}" fill="#fff"/>`
      + `<svg x="0" y="0" width="${CANVAS}" height="${CANVAS}" viewBox="${sumBox}">${overlay ? `<g opacity="${eq.overlay_opacity}">${resultMarkup}</g>` : ''}${sumMarkup}</svg>`
      + `<text x="${CANVAS + 150}" y="${CANVAS / 2 + 60}" font-size="180" text-anchor="middle" font-family="serif">=</text>`
      + `<svg x="${CANVAS + 300}" y="0" width="${CANVAS}" height="${CANVAS}" viewBox="${resultBox}">${resultMarkup}</svg></svg>`;
  }
  function download(blob: Blob, file: string) {
    const a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = file; a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  }
  const fname = () => slugKey(eq.name || 'equation');
  function exportSvg() { download(new Blob([exportSvgText()], { type: 'image/svg+xml' }), `${fname()}.svg`); }
  function exportPng() {
    const img = new Image();
    img.onload = () => {
      const c = document.createElement('canvas'); c.width = 1150; c.height = 500;
      const g = c.getContext('2d')!; g.fillStyle = '#fff'; g.fillRect(0, 0, c.width, c.height); g.drawImage(img, 0, 0, c.width, c.height);
      c.toBlob((b) => b && download(b, `${fname()}.png`), 'image/png');
    };
    img.src = svgUrl(exportSvgText());
  }
  async function ask() { if (!key) await save(); if (key) onAsk(key); }
  const drop = (e: DragEvent, s: number | 'result') => { const k = e.dataTransfer?.getData('application/x-ws-symbol'); if (k) { e.preventDefault(); fill(k, s); } };
</script>

<div class="eq" class:narrow class:short>
  <div class="head">
    <input class="name" bind:value={eq.name} placeholder="Equation name" aria-label="Equation name" enterkeyhint="done" />
    <select aria-label="Saved equations" value={key ?? ''} onchange={(e) => open(e.currentTarget.value)}>
      <option value="">New equation</option>
      {#each saved as s (s.key)}<option value={s.key}>{s.name}</option>{/each}
    </select>
  </div>

  <div class="row" role="list" bind:this={listEl} onpointerdown={swipeDown} onpointerup={swipeUp} onpointercancel={() => (swipe = null)}>
    {#each slots as s, i (s)}
      {#if i > 0}<button type="button" class="op" title="Switch between + and → (becomes)" aria-label={`Operator ${eq.ops[i - 1]}: tap to switch`} onclick={() => flipOp(i - 1)}>{eq.ops[i - 1]}</button>{/if}
      {@render slot(s)}
    {/each}
    <button type="button" class="add" onclick={() => { eq = addSlot(eq); pick(eq.left.length - 1); }}>+ add term</button>
    <span class="op eqsign">=</span>
    {@render slot('result')}
  </div>
  {#if narrow}<p class="hint">Swipe sideways to step between terms · {active === 'result' ? 'result' : `term ${Number(active) + 1}`} selected</p>{/if}

  {#if editing !== null}
    {@const t = term(editing)}
    <div class="edit">
      <div class="ehead">
        <button type="button" aria-label="Previous term" onclick={() => step(-1)}>‹</button>
        <b>Adjust {editing === 'result' ? 'the result' : `term ${Number(editing) + 1}`}</b>
        <button type="button" aria-label="Next term" onclick={() => step(1)}>›</button>
      </div>
      <div class="stepper"><span>Scale</span>
        <button type="button" aria-label="Scale down" onclick={() => setTerm(editing!, { ...t, scale: Math.max(0.05, Math.round(t.scale / 1.1 * 100) / 100) })}>−</button>
        <input type="number" inputmode="decimal" aria-label="Scale" value={t.scale.toFixed(2)} onchange={(e) => { const v = Number(e.currentTarget.value); if (v > 0) setTerm(editing!, { ...t, scale: v }); }} />
        <button type="button" aria-label="Scale up" onclick={() => setTerm(editing!, { ...t, scale: Math.min(20, Math.round(t.scale * 1.1 * 100) / 100) })}>+</button></div>
      <div class="stepper"><span>Turn °</span>
        <button type="button" aria-label="Turn left 1 degree" onclick={() => setTerm(editing!, { ...t, rotation: t.rotation - 1 })}>−</button>
        <input type="number" inputmode="numeric" aria-label="Turn degrees" value={Math.round(t.rotation)} onchange={(e) => { const v = Number(e.currentTarget.value); if (Number.isFinite(v)) setTerm(editing!, { ...t, rotation: Math.round(v) }); }} />
        <button type="button" aria-label="Turn right 1 degree" onclick={() => setTerm(editing!, { ...t, rotation: t.rotation + 1 })}>+</button></div>
      <label>Scale {t.scale.toFixed(2)}<input type="range" min="0.2" max="4" step="0.01" value={t.scale} oninput={(e) => setTerm(editing!, { ...t, scale: Number(e.currentTarget.value) })} /></label>
      <label>Rotate {Math.round(t.rotation)}°<input type="range" min="-180" max="180" step="1" value={t.rotation} oninput={(e) => setTerm(editing!, { ...t, rotation: Number(e.currentTarget.value) })} /></label>
      <label>Opacity {Math.round(t.opacity * 100)}%<input type="range" min="0.05" max="1" step="0.05" value={t.opacity} oninput={(e) => setTerm(editing!, { ...t, opacity: Number(e.currentTarget.value) })} /></label>
      <div class="btns">
        <button type="button" onclick={() => setTerm(editing!, { ...t, flip_x: !t.flip_x })}>Flip ↔</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, flip_y: !t.flip_y })}>Flip ↕</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, rotation: t.rotation + 90 })}>Turn 90°</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, dx: t.dx - 10 })} aria-label="Move left">←</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, dx: t.dx + 10 })} aria-label="Move right">→</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, dy: t.dy - 10 })} aria-label="Move up">↑</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, dy: t.dy + 10 })} aria-label="Move down">↓</button>
        <button type="button" onclick={() => setTerm(editing!, { ...t, scale: 1, rotation: 0, flip_x: false, flip_y: false, opacity: 1, dx: 0, dy: 0 })}>Reset</button>
        <button type="button" class="primary" onclick={() => (editing = null)}>Done</button>
      </div>
    </div>
  {/if}

  <div class="preview">
    <figure>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <svg bind:this={sumSvg} viewBox={sumBox} aria-label="Sum of the terms: drag a term to move it" style="background:#fbf7ec" tabindex="0"
           role="application" onkeydown={previewKey} onpointermove={termMove} onpointerup={termUp} onpointercancel={termUp}
           onpointerdown={() => (selectedTerm = null)}>
        {#if overlay}<g opacity={eq.overlay_opacity} pointer-events="none">{@html resultMarkup}</g>{/if}
        {#each stage as i (i)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <g class="term" class:sel={selectedTerm === i} onpointerdown={(e) => termDown(e, i)}>{@html termMarkup(eq.left[i])}</g>
        {/each}
      </svg>
      <figcaption>{eq.ops.includes('→') ? 'Last stage, layered' : 'Terms layered'}{overlay ? ' over the result' : ''} · drag a term to move it{selectedTerm !== null ? ' · arrows nudge, PageUp/PageDown restack' : ''}</figcaption>
    </figure>
    <figure>
      <svg viewBox={resultBox} aria-label="Result" style="background:#fbf7ec">
        {@html resultMarkup}
      </svg>
      <figcaption>Result</figcaption>
    </figure>
  </div>
  {#if selectedTerm !== null && eq.left[selectedTerm]}
    <div class="btns order">
      <b>Term {selectedTerm + 1}: {about(eq.left[selectedTerm]).title}</b>
      <button type="button" onclick={() => stack(selectedTerm!, 'front')}>To front</button>
      <button type="button" onclick={() => stack(selectedTerm!, 'up')}>Raise</button>
      <button type="button" onclick={() => stack(selectedTerm!, 'down')}>Lower</button>
      <button type="button" onclick={() => stack(selectedTerm!, 'back')}>To back</button>
      <button type="button" onclick={() => (editing = selectedTerm)}>✎ Adjust</button>
    </div>
  {/if}
  <div class="btns">
    <label class="chk"><input type="checkbox" bind:checked={overlay} /> Overlay result</label>
    {#if overlay}<label class="op-slider">Result opacity <input type="range" min="0.05" max="1" step="0.05" bind:value={eq.overlay_opacity} /></label>{/if}
  </div>
  <textarea bind:value={eq.notes} rows="2" placeholder="Notes" aria-label="Equation notes"></textarea>
  <div class="btns">
    <button type="button" class="primary" onclick={() => save()}>{key ? 'Save' : 'Save new'}</button>
    {#if key}<button type="button" onclick={() => save(true)}>Save as copy</button>{/if}
    <button type="button" onclick={exportSvg}>Export SVG</button>
    <button type="button" onclick={exportPng}>Export PNG</button>
    <button type="button" onclick={ask}>Ask the assistant</button>
    <button type="button" onclick={() => { load(blank(), null); onOpenEq(null); }}>Clear</button>
  </div>
  {#if saveState}<p class="savestate {saveState.cls}" data-test="eq-save-state" role="status">{saveState.text}</p>{/if}
  {#if status}<p class="status" role="status">{status}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

{#snippet slot(s: number | 'result')}
  {@const t = term(s)}
  {@const a = about(t)}
  {@const src = t.kind === 'symbol' && t.ref ? thumbs.get(t.ref) : null}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="slot" class:active={active === s} class:empty={t.kind === 'empty'} class:result={s === 'result'} role="listitem" data-slot={s}
       ondragover={(e) => { if (e.dataTransfer?.types.includes('application/x-ws-symbol')) e.preventDefault(); }} ondrop={(e) => drop(e, s)}>
    <button type="button" class="pick" aria-label={`Slot ${s === 'result' ? 'result' : Number(s) + 1}: ${a.title}`} onclick={() => pick(s)}>
      {#if t.kind === 'symbol' && t.ref && src}<img {src} alt="" style:transform={`rotate(${t.rotation}deg) scale(${t.flip_x ? -1 : 1}, ${t.flip_y ? -1 : 1})`} />
      {:else if t.kind === 'symbol' && t.ref}<span class="plus" aria-label="Loading symbol">…</span>
      {:else if t.kind !== 'empty'}<svg viewBox={fit([t])}>{@html termMarkup({ ...t, opacity: 1 })}</svg>
      {:else}<span class="plus">?</span>{/if}
    </button>
    <div class="cap"><b>{a.title}</b><small>{a.sub}</small>{#if a.src}<a href={a.src} target="_blank" rel="noopener noreferrer">source</a>{/if}</div>
    <div class="tools">
      {#if t.kind !== 'empty'}<button type="button" title="Rotate, flip, scale" aria-label="Adjust" onclick={() => { active = s; editing = s; }}>✎</button>{/if}
      {#if crop}<button type="button" title="Use the page crop" onclick={() => useCrop(s)}>✂</button>{/if}
      {#if comps.length}
        <select aria-label="Use a saved composition" onchange={(e) => { useComp(s, e.currentTarget.value); e.currentTarget.value = ''; }}>
          <option value="">⧉</option>{#each comps as c (c.key)}<option value={c.key}>{c.data.name}</option>{/each}
        </select>
      {/if}
      {#if s !== 'result'}<button type="button" title="Remove this slot" onclick={() => { eq = removeSlot(eq, s); active = 0; }}>×</button>
      {:else if t.kind !== 'empty'}<button type="button" title="Clear the result" onclick={() => setTerm('result', emptyTerm())}>×</button>{/if}
    </div>
  </div>
{/snippet}

<style>
  .eq { --paper: #fbf7ec; display: grid; gap: 10px; padding: 8px 10px 14px; overflow-y: auto; overflow-x: hidden; min-height: 0; flex: 1; align-content: start; overscroll-behavior: contain; }
  .head { display: flex; gap: 6px; flex-wrap: wrap; }
  .name { flex: 1 1 200px; min-width: 0; }
  .head select { flex: 1 1 160px; min-width: 0; }
  input, select, textarea { font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 8px 10px; min-height: 44px; box-sizing: border-box; max-width: 100%; }
  textarea { width: 100%; resize: vertical; overflow-wrap: anywhere; }
  .row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .slot { width: 124px; display: grid; gap: 4px; justify-items: center; padding: 6px; border-radius: 12px; border: 2px solid var(--line); background: var(--panel); box-sizing: border-box; }
  .slot.active { border-color: var(--accent); box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 35%, transparent); }
  .pick { width: 104px; height: 104px; padding: 4px; border-radius: 10px; border: 1px solid var(--line); background: var(--paper); cursor: pointer; display: grid; place-items: center; }
  .pick img, .pick svg { width: 100%; height: 100%; object-fit: contain; }
  .plus { font-size: 2rem; color: #8a7a62; }
  .slot.empty .pick { border-style: dashed; }
  .cap { display: grid; gap: 1px; text-align: center; font-size: 0.78rem; width: 100%; overflow-wrap: anywhere; }
  .cap small { color: var(--muted); font-size: 0.7rem; }
  .cap a { color: var(--focus); font-size: 0.72rem; padding: 4px 0; }
  .tools { display: flex; gap: 4px; flex-wrap: wrap; justify-content: center; }
  .tools button, .tools select { min-height: 44px; min-width: 44px; padding: 0 6px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font-size: 1rem; }
  .tools select { width: 52px; }
  .op { min-width: 44px; min-height: 44px; border-radius: 999px; border: 1px solid var(--line); background: var(--panel-2); color: var(--accent); font: 700 1.3rem system-ui, sans-serif; cursor: pointer; }
  .eqsign { display: grid; place-items: center; cursor: default; }
  .add { min-height: 44px; padding: 0 12px; border-radius: 12px; border: 2px dashed var(--line); background: none; color: var(--text); cursor: pointer; font: inherit; }
  .hint { margin: -4px 0 0; font-size: 0.75rem; color: var(--muted); text-align: center; }
  .edit { display: grid; gap: 8px; padding: 10px; border: 1px solid var(--accent); border-radius: 12px; background: var(--panel); }
  .ehead { display: flex; align-items: center; gap: 8px; }
  .ehead b { flex: 1; text-align: center; }
  .ehead button { min-width: 44px; min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 1.4rem; cursor: pointer; }
  .stepper { display: grid; grid-template-columns: minmax(56px, 1fr) 48px minmax(64px, 96px) 48px; gap: 6px; align-items: center; font-size: 0.85rem; color: var(--muted); }
  .stepper button { min-height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 1.2rem; cursor: pointer; }
  .stepper input { width: 100%; text-align: center; padding: 6px 4px; }
  .edit label { display: grid; gap: 2px; font-size: 0.8rem; color: var(--muted); }
  .edit input[type='range'] { padding: 0; min-height: 36px; accent-color: var(--accent); }
  .preview { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  figure { margin: 0; display: grid; gap: 4px; }
  figure svg { width: 100%; aspect-ratio: 1; border-radius: 10px; touch-action: none; }
  .term { cursor: grab; }
  .term.sel { filter: drop-shadow(0 0 6px #1f6fb2); }
  .order b { font-size: 0.85rem; flex-basis: 100%; }
  figure svg:focus-visible { outline: 3px solid var(--focus); }
  figcaption { font-size: 0.75rem; color: var(--muted); text-align: center; }
  .btns { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
  .btns button { min-height: 44px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.9rem; }
  .primary { background: var(--accent) !important; color: var(--on-accent, #17120b) !important; border: 0 !important; font-weight: 700; }
  .chk { display: flex; align-items: center; gap: 8px; font-size: 0.85rem; min-height: 44px; }
  .chk input { min-height: 0; width: 22px; height: 22px; }
  .op-slider { display: flex; align-items: center; gap: 6px; font-size: 0.8rem; color: var(--muted); flex: 1 1 180px; }
  .op-slider input { padding: 0; min-height: 36px; width: 100%; }
  .savestate { margin: 0; font-size: 0.8rem; font-weight: 600; }
  .savestate.ok { color: var(--ok, #9be3b4); }
  .savestate.warn { color: var(--warn, #ffd58a); }
  .status { margin: 0; color: var(--ok, #9be3b4); font-size: 0.85rem; }
  .error { margin: 0; background: var(--err-bg, #4a1d17); color: var(--err, #ffd6cf); padding: 8px 10px; border-radius: 10px; }
  button:focus-visible, input:focus-visible, select:focus-visible, textarea:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }

  /* Phone: preview first, then the terms stacked top to bottom with the operator between, result last. */
  .narrow .preview { order: -1; }
  .narrow .head { order: -2; }
  .narrow .row { flex-direction: column; flex-wrap: nowrap; align-items: stretch; gap: 4px; touch-action: pan-y; }
  .narrow .slot { width: 100%; grid-template-columns: 76px minmax(0, 1fr) auto; grid-template-rows: auto; justify-items: start; align-items: center; gap: 10px; padding: 6px 8px; }
  .narrow .pick { width: 76px; height: 76px; }
  .narrow .cap { text-align: left; }
  .narrow .tools { flex-wrap: nowrap; justify-content: flex-end; }
  .narrow .op, .narrow .eqsign { align-self: center; }
  .narrow .add { align-self: center; }
  .narrow .preview { grid-template-columns: repeat(2, minmax(0, 170px)); justify-content: center; }

  /* Sideways phone / tabletop: little height, so small previews first and compact slots. */
  .short .preview { order: -1; grid-template-columns: repeat(2, minmax(0, 150px)); justify-content: start; }
  .short .head { order: -2; }
  .short .slot { width: 104px; padding: 4px; }
  .short .pick { width: 80px; height: 80px; }
  .short .cap small, .short .cap a { display: none; }
</style>
