<script lang="ts">
  // The symbol library: set picker (grouped by category), search, date / verification / archive filters,
  // a virtualised symbol grid and the source-and-provenance panel. Shared by the lab view and the page reader,
  // so both show exactly the same library. The owner loads the sets and decides what a pick does.
  import { untrack } from 'svelte';
  import { LazyMap, svgUrl, thumbSvg, type SymbolItem, type SymbolSet } from '../lib/lab';
  import { extras } from '../lib/extras';
  import { gridWindow } from '../lib/virtual';
  import { DATE_MAX, DATE_MIN, compareByDate, cutoffOf, dateBadge, isFaulty, passesFilter, rangeOf, safeUrl } from '../lib/provenance';
  import { feat } from '../lib/featurestore.svelte';
  import { matchSymbolScore } from '../lib/symbol-picker';

  let { m, sets, loading = false, error = null, onRetry = () => {}, onPick, onClose = () => {}, onSearchFocus = () => {},
        inSheet = false, pickHint = 'Matching symbols · ↑↓ + Enter to add', pickLabel = 'Add to canvas', draggable = true }: {
    m: string; sets: SymbolSet[]; loading?: boolean; error?: string | null; onRetry?: () => void;
    onPick: (key: string) => void; onClose?: () => void; onSearchFocus?: () => void;
    inSheet?: boolean; pickHint?: string; pickLabel?: string; draggable?: boolean;
  } = $props();

  const store = {
    get: (k: string) => { try { return localStorage.getItem(k); } catch { return null; } },
    set: (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* no storage */ } },
  };
  let rootEl: HTMLElement | undefined = $state();
  let vw = $state(typeof innerWidth === 'number' ? innerWidth : 1200);
  $effect(() => { const r = () => (vw = innerWidth); addEventListener('resize', r); return () => removeEventListener('resize', r); });

  let filter = $state('');
  let setFilter = $state('');
  let showArchived = $state(store.get('ws-lab-archived') === '1');
  $effect(() => { store.set('ws-lab-archived', showArchived ? '1' : '0'); });
  // The set opened last (shared with the lab view), else the set an extra prefers, else the first set with symbols.
  $effect(() => {
    const got = sets;
    untrack(() => {
      if (setFilter && got.some((s) => s.id === setFilter)) return;
      const last = store.get(`ws-lab-set-v3:${m}`);
      setFilter =
        got.find((s) => s.id === last && !s.archived)?.id ??
        preferredSet(got)?.id ??
        got.find((s) => s.items.length && !s.archived)?.id ?? '';
    });
  });

  const items = $derived(new Map(sets.flatMap((s) => s.items).map((i) => [i.key, i])));
  const thumbs = $derived(new LazyMap(items, (i) => svgUrl(thumbSvg(i))));
  let yearsOpen = $state(false);
  let setMenuOpen = $state(false);
  let setQuery = $state('');
  let setSearchEl: HTMLInputElement | undefined = $state();
  let setActive = $state(0);
  let symActive = $state(0);
  let fromText = $state<string | number>('');
  let toText = $state<string | number>('');
  let includeUndated = $state(false);
  let verifiedOnly = $state(false);
  let showFaulty = $state(false);
  let sortByDate = $state(false);
  const yearOf = (v: unknown) => { const t = String(v ?? '').trim(); const n = Number(t); return t && Number.isFinite(n) ? Math.round(n) : null; };
  const from = $derived(yearOf(fromText));
  const to = $derived(yearOf(toText));
  const dateFilter = $derived({ from, to, includeUndated, verifiedOnly, showFaulty });
  const range = $derived(rangeOf(dateFilter));
  const rangeLabel = $derived(range ? (range[0] === range[1] ? String(range[0]) : `${range[0]}–${range[1]}`) : 'any date');
  const preset = extras.datePreset ?? null;
  const isPreset = $derived(!!preset && range?.[0] === preset.from && range?.[1] === preset.to);
  const activeFilterCount = $derived((range ? 1 : 0) + (verifiedOnly ? 1 : 0) + (sortByDate ? 1 : 0) + (showFaulty ? 1 : 0) + (showArchived ? 1 : 0));
  const badges = $derived(new Map<string, string | null>(sets.flatMap((s) => s.items).map((i) => [i.key, dateBadge(i.provenance)])));
  const setNames = $derived(new Map(sets.flatMap((s) => s.items.map((i) => [i.key, shortName(s.name)] as const))));
  const shownSets = $derived(sets.filter((s) => showArchived || !s.archived || s.id === setFilter));
  const archivedCount = $derived(sets.filter((s) => s.archived).length);
  const totalShownCount = $derived(shownSets.reduce((n, s) => n + s.items.length, 0));
  const currentSet = $derived(shownSets.find((s) => s.id === setFilter) ?? null);
  // Headings of the set list: an extra may group sets its own way; otherwise your own sets, then the rest.
  const MINE = 'Your symbols', SETS = 'Symbol sets';
  function setCategory(s: SymbolSet): string {
    return extras.symbolSets?.category(s) ?? (s.id === 'user' ? MINE : SETS);
  }
  const CAT_ORDER = extras.symbolSets?.order ?? [MINE, SETS];
  function preferredSet(got: SymbolSet[]): SymbolSet | undefined {
    const rank = extras.symbolSets?.preferred;
    if (!rank) return undefined;
    return got.filter((s) => s.items.length && !s.archived && rank(s) > 0).sort((a, b) => rank(b) - rank(a))[0];
  }
  const groupedSets = $derived.by(() => {
    const q = setQuery.trim().toLowerCase();
    const list = q ? shownSets.filter((s) => `${s.name} ${s.id} ${setCategory(s)}`.toLowerCase().includes(q)) : shownSets;
    const map = new Map<string, SymbolSet[]>();
    for (const c of CAT_ORDER) map.set(c, []);
    for (const s of list) {
      const c = setCategory(s);
      if (!map.has(c)) map.set(c, []);
      map.get(c)!.push(s);
    }
    return [...map.entries()].filter(([, arr]) => arr.length > 0);
  });
  const flatSetOptions = $derived.by<{ id: string; name: string; count: number }[]>(() => {
    const out: { id: string; name: string; count: number }[] = [];
    if (!setQuery.trim()) out.push({ id: '', name: 'All sets', count: totalShownCount });
    for (const [, arr] of groupedSets) for (const s of arr) out.push({ id: s.id, name: shortName(s.name), count: s.items.length });
    return out;
  });
  $effect(() => { void setQuery; void flatSetOptions.length; if (setActive >= flatSetOptions.length) setActive = 0; });

  function openSetMenu() {
    setMenuOpen = !setMenuOpen;
    if (setMenuOpen) {
      setQuery = '';
      setActive = Math.max(0, flatSetOptions.findIndex((o) => o.id === setFilter));
      setTimeout(() => setSearchEl?.focus(), 20);
    }
  }
  function pickSet(id: string) { setFilter = id; setMenuOpen = false; setQuery = ''; }
  function onSetSearchKey(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { e.preventDefault(); if (flatSetOptions.length) setActive = (setActive + 1) % flatSetOptions.length; }
    else if (e.key === 'ArrowUp') { e.preventDefault(); if (flatSetOptions.length) setActive = (setActive - 1 + flatSetOptions.length) % flatSetOptions.length; }
    else if (e.key === 'Enter') { if (flatSetOptions[setActive]) { e.preventDefault(); pickSet(flatSetOptions[setActive].id); } }
    else if (e.key === 'Escape') { e.preventDefault(); setMenuOpen = false; }
  }
  const matches = $derived.by(() => {
    const q = filter.trim();
    const pool = shownSets.filter((s) => !setFilter || s.id === setFilter);
    let all = pool.flatMap((s) => s.items);
    if (range || verifiedOnly || !showFaulty) all = all.filter((i) => passesFilter(i.provenance, dateFilter));
    if (q) {
      const scored: { item: SymbolItem; score: number; idx: number }[] = [];
      for (let idx = 0; idx < all.length; idx++) {
        const it = all[idx];
        const score = matchSymbolScore({ key: it.key, label: it.name, aliases: [it.id, ...it.tags], subtitle: setNames.get(it.key) ?? '' }, q);
        if (score >= 0) scored.push({ item: it, score, idx });
      }
      scored.sort((a, b) => a.score - b.score || a.item.name.length - b.item.name.length || a.idx - b.idx);
      all = scored.map((s) => s.item);
    }
    if (sortByDate) all = [...all].sort((a, b) => compareByDate(a.provenance, b.provenance));
    return all;
  });
  function onSymSearchKey(e: KeyboardEvent) {
    if (!matches.length) return;
    const cols = Math.max(1, win.cols);
    const go = (i: number) => { e.preventDefault(); symActive = i; scrollSymIntoView(i); };
    if (e.key === 'ArrowDown') go(Math.min(matches.length - 1, symActive + cols));
    else if (e.key === 'ArrowUp') go(Math.max(0, symActive - cols));
    else if (e.key === 'ArrowRight' && filter === '') go(Math.min(matches.length - 1, symActive + 1));
    else if (e.key === 'ArrowLeft' && filter === '') go(Math.max(0, symActive - 1));
    else if (e.key === 'Enter') { const it = matches[Math.min(symActive, matches.length - 1)]; if (it) { e.preventDefault(); onPick(it.key); } }
    else if (e.key === 'Escape' && filter) { e.preventDefault(); filter = ''; symActive = 0; }
  }
  function scrollSymIntoView(index: number) {
    if (!gridEl) return;
    const cols = Math.max(1, win.cols);
    const top = Math.floor(index / cols) * ROW_H, bot = top + ROW_H;
    if (top < gridEl.scrollTop) gridEl.scrollTop = top;
    else if (bot > gridEl.scrollTop + gridEl.clientHeight) gridEl.scrollTop = Math.max(0, bot - gridEl.clientHeight);
  }
  const faultyCount = $derived(sets.reduce((n, s) => n + s.items.filter((i) => isFaulty(i.provenance)).length, 0));
  let infoKey = $state<string | null>(null);
  const info = $derived(infoKey ? items.get(infoKey) ?? null : null);
  const infoSet = $derived(infoKey ? sets.find((s) => infoKey!.startsWith(`${s.id}:`))?.name ?? '' : '');
  /** Open the source panel for a symbol (used by owners, e.g. a placed symbol on a page). */
  export function showInfo(key: string) { infoKey = key; }
  const setRange = (a: number | null, b: number | null) => { fromText = a === null ? '' : String(a); toText = b === null ? '' : String(b); };
  const clampYear = (v: number) => Math.max(DATE_MIN, Math.min(DATE_MAX, Math.round(v)));
  function onInfoKey(e: KeyboardEvent) {
    if (e.key === 'Escape') { if (infoKey) infoKey = null; else if (setMenuOpen) setMenuOpen = false; }
  }
  const TILE_W = 66, ROW_H = 74;
  let gridEl: HTMLElement | undefined = $state();
  let gridTop = $state(0), gridW = $state(320), gridH = $state(400);
  const win = $derived(gridWindow(matches.length, gridW - 12, TILE_W, ROW_H, gridTop, gridH));
  const shownItems = $derived(matches.slice(win.first, win.last));
  $effect(() => { void setFilter; void filter; void fromText; void toText; void includeUndated; void verifiedOnly; void showFaulty; void sortByDate; symActive = 0; if (gridEl) gridEl.scrollTop = 0; gridTop = 0; });
  $effect(() => { if (setFilter) store.set(`ws-lab-set-v3:${m}`, setFilter); });
  $effect(() => {
    const el = gridEl;
    if (!el) return;
    const ro = new ResizeObserver(() => { gridW = el.clientWidth; gridH = el.clientHeight; });
    ro.observe(el);
    return () => ro.disconnect();
  });
  const shortName = (s: string) => (extras.symbolSets?.shortName?.(s) ?? s).replace(/\s*\(.*$/, '').replace(/:.*$/, '');
  const dragStart = (e: DragEvent, key: string) => { e.dataTransfer?.setData('application/x-ws-symbol', key); if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy'; };
</script>

<svelte:window onkeydown={onInfoKey} />

{#if info}
  {@const pv = info.provenance ?? null}
  <div class="infoscrim" role="presentation" onclick={() => (infoKey = null)}></div>
  <div class="infopanel" class:narrow={vw < 700} role="dialog" aria-modal="true" aria-label={`Source of ${info.name}`} data-test="provenance-panel">
    <div class="infohead">
      <img src={thumbs.get(info.key)} alt="" width="56" height="56" />
      <div><strong>{info.name}</strong><div class="muted">{infoSet}</div></div>
      {#if extras.repair}<button type="button" class="chip" data-test="info-quick-repair" onclick={() => { const it = info!; infoKey = null; extras.repair?.open({ m, key: it.key, glyph: it.id, label: it.name, svg: it.svg }); }}>✏ Repair / Edit</button>{/if}
      <button type="button" class="chip" onclick={() => { onPick(info!.key); infoKey = null; }}>{pickLabel}</button>
      <button type="button" class="chip" aria-label="Close details" onclick={() => (infoKey = null)}>✕</button>
    </div>
    {#if !pv}
      <p class="muted">No provenance recorded for this symbol: undated and unverified.{info.source ? ` Source: ${info.source}` : ''}</p>
    {/if}
    <dl>
      <dt>Source</dt><dd>{pv?.citation ?? info.source ?? '—'}</dd>
      {#if pv?.url}<dt>Link</dt><dd>{#if safeUrl(pv.url)}<a href={safeUrl(pv.url)} target="_blank" rel="noopener noreferrer">{pv.url}</a>{:else}{pv.url}{/if}</dd>{/if}
      <dt>Date</dt><dd>{badges.get(info.key) ?? 'undated'}{pv?.date_basis ? ` · ${pv.date_basis}` : ''}</dd>
      <dt>Confidence</dt><dd>{pv?.date_confidence ?? 'none'}</dd>
      {#if pv?.date_source}<dt>Date source</dt><dd>{pv.date_source}</dd>{/if}
      {#if cutoffOf(pv, feat.f.date_cutoff)}{@const c = cutoffOf(pv, feat.f.date_cutoff)!}<dt>Before {c.year}</dt><dd>{c.value}</dd>{/if}
      <dt>Licence</dt><dd>{pv?.licence ?? '—'}</dd>
      <dt>How produced</dt><dd>{pv?.produced ?? '—'}</dd>
      <dt>Verified</dt><dd class:bad={pv?.verified !== true}>{pv?.verified === true ? 'yes' : 'no'}{pv?.verified_note ? ` · ${pv.verified_note}` : ''}</dd>
      <dt>Meaning</dt><dd>{pv?.meaning ?? 'none stated'}{pv?.meaning && pv.meaning_source ? ` (${pv.meaning_source})` : ''}</dd>
      {#if pv?.flags?.length}<dt>Flags</dt><dd class="flags">{#each pv.flags as f}<span class="flag">{f}</span>{/each}</dd>{/if}
    </dl>
  </div>
{/if}

<div class="sb" bind:this={rootEl}>
  <div class="picker">
    <div class="phead">
      <div class="prow">
        <div class="searchbox">
          <input type="search" placeholder={`Find ${currentSet ? shortName(currentSet.name) : `${totalShownCount || ''} symbols`} (p, sh, @150)…`} aria-label="Search symbols" data-test="lab-symbol-search" bind:value={filter} enterkeyhint="search"
                 onfocus={() => onSearchFocus()}
                 onkeydown={onSymSearchKey} />
          {#if filter}<button type="button" class="clrbtn" aria-label="Clear search" onclick={() => { filter = ''; symActive = 0; }}>✕</button>{/if}
          <span class="mcount" title={pickHint}>{matches.length}</span>
        </div>
        {#if inSheet}<button type="button" class="ibtn compact" aria-label="Close the symbol picker" data-test="close-picker" onclick={() => onClose()}>✕</button>{/if}
      </div>
      <div class="filters" role="toolbar" aria-label="Symbol sets and dates">
        <div class="setdrop">
          <button type="button" class="settrigger" class:open={setMenuOpen} aria-expanded={setMenuOpen} aria-haspopup="listbox" data-test="set-picker-btn" onclick={openSetMenu} title={currentSet ? currentSet.name : 'All symbol sets'}>
            <span class="setlbl">{currentSet ? shortName(currentSet.name) : 'All sets'}</span>
            <span class="setnum">{currentSet ? currentSet.items.length : totalShownCount}</span>
            <span class="caret" aria-hidden="true">{setMenuOpen ? '▴' : '▾'}</span>
          </button>
        </div>
        {#if filter.trim() && setFilter}
          <button type="button" class="fbtn" title="Search across all symbol sets" onclick={() => (setFilter = '')}>All sets</button>
        {/if}
        <button type="button" class="fbtn" class:on={yearsOpen || activeFilterCount > 0} aria-expanded={yearsOpen} data-test="dates" onclick={() => (yearsOpen = !yearsOpen)} title="Date range, verification & archive filters">
          ⏳{activeFilterCount ? ` ${activeFilterCount}` : ' Filter'}
        </button>
      </div>
      {#if setMenuOpen}
        <button type="button" class="setscrim" aria-label="Close set menu" onclick={() => (setMenuOpen = false)}></button>
        <div class="setmenu" role="listbox" aria-label="Symbol sets" data-test="set-picker-menu">
          <div class="setsearch">
            <input bind:this={setSearchEl} type="search" bind:value={setQuery} placeholder="Filter sets (v3, hand, cipher, alch…)" aria-label="Filter symbol sets" onkeydown={onSetSearchKey} />
            {#if setQuery}<button type="button" class="clrbtn" aria-label="Clear set filter" onclick={() => (setQuery = '')}>✕</button>{/if}
          </div>
          <div class="setlist">
            {#if !setQuery.trim()}
              <button type="button" role="option" class="setopt" class:on={setFilter === ''} class:kb={flatSetOptions[setActive]?.id === ''} aria-selected={setFilter === ''} onclick={() => pickSet('')}>
                <span class="sonm">All sets</span><span class="soct">{totalShownCount}</span>
              </button>
            {/if}
            {#each groupedSets as [cat, list] (cat)}
              <div class="setcat">{cat}</div>
              {#each list as s (s.id)}
                <button type="button" role="option" class="setopt" class:on={setFilter === s.id} class:kb={flatSetOptions[setActive]?.id === s.id} aria-selected={setFilter === s.id} onclick={() => pickSet(s.id)} title={s.name}>
                  <span class="sonm">{shortName(s.name)}{s.archived ? ' · arch' : ''}</span>
                  <span class="soct">{s.items.length}</span>
                </button>
              {/each}
            {/each}
            {#if groupedSets.length === 0}<p class="muted pad">No sets match “{setQuery}”.</p>{/if}
          </div>
          {#if flatSetOptions.length > 8}
            <div class="setfoot"><span>↑↓ + Enter · scroll for more ↓</span><span>{flatSetOptions.length} sets</span></div>
          {/if}
        </div>
      {/if}
      {#if yearsOpen}
        <div class="years" data-test="dates-panel">
          <div class="ychips">
            {#if preset}<button type="button" class="chip sm" class:on={isPreset} aria-pressed={isPreset} data-test="preset" title={preset.label} onclick={() => (isPreset ? setRange(null, null) : setRange(preset.from, preset.to))}>{preset.from}–{preset.to}</button>{/if}
            <button type="button" class="chip sm" class:on={verifiedOnly} aria-pressed={verifiedOnly} data-test="verified" onclick={() => (verifiedOnly = !verifiedOnly)}>✓ Verified</button>
            <button type="button" class="chip sm" class:on={includeUndated} aria-pressed={includeUndated} data-test="undated" onclick={() => (includeUndated = !includeUndated)}>Undated</button>
            <button type="button" class="chip sm" class:on={sortByDate} aria-pressed={sortByDate} data-test="sort" onclick={() => (sortByDate = !sortByDate)}>Sort date</button>
            <button type="button" class="chip sm" class:on={showFaulty} aria-pressed={showFaulty} data-test="faulty" title="Tracings found wrong against their source" onclick={() => (showFaulty = !showFaulty)}>Faulty{faultyCount ? ` (${faultyCount})` : ''}</button>
            {#if archivedCount}<button type="button" class="chip sm" class:on={showArchived} aria-pressed={showArchived} data-test="show-archived" onclick={() => (showArchived = !showArchived)}>Archived {archivedCount}</button>{/if}
            {#if range || verifiedOnly || sortByDate || showFaulty}<button type="button" class="chip sm" onclick={() => { setRange(null, null); verifiedOnly = false; sortByDate = false; showFaulty = false; }}>Reset</button>{/if}
          </div>
          <div class="yrow"><label>From <input type="number" inputmode="numeric" min={DATE_MIN} max={DATE_MAX} bind:value={fromText} placeholder="any" aria-label="From year" /></label>
            <input class="rng" type="range" min={DATE_MIN} max={DATE_MAX} step="5" aria-label="From year slider" value={from ?? DATE_MIN} oninput={(e) => (fromText = String(clampYear(Number(e.currentTarget.value))))} /></div>
          <div class="yrow"><label>To <input type="number" inputmode="numeric" min={DATE_MIN} max={DATE_MAX} bind:value={toText} placeholder="any" aria-label="To year" /></label>
            <input class="rng" type="range" min={DATE_MIN} max={DATE_MAX} step="5" aria-label="To year slider" value={to ?? DATE_MAX} oninput={(e) => (toText = String(clampYear(Number(e.currentTarget.value))))} /></div>
        </div>
      {/if}
    </div>
    <div class="pgrid" bind:this={gridEl} onscroll={(e) => (gridTop = e.currentTarget.scrollTop)} data-test="picker-grid">
      {#if loading && sets.length === 0}<p class="muted pad">Loading symbols…</p>
      {:else if error && sets.length === 0}<p class="muted pad">Couldn't load symbols: {error} <button type="button" class="link" onclick={onRetry}>Retry</button></p>
      {:else if sets.length === 0}<p class="muted pad">No symbol sets yet. Agents add them through the agent API or MCP, and "Save as symbol" adds your own.</p>{/if}
      {#if matches.length === 0 && sets.length}
        <p class="muted pad">No symbols match{range ? ` (${rangeLabel})` : ''}{verifiedOnly ? ' · verified only' : ''}.
          {#if setFilter && filter.trim()}<button type="button" class="link" onclick={() => (setFilter = '')}>Search all sets</button>{/if}
        </p>
      {/if}
      <div class="vgrid" style:padding-top={`${win.padTop}px`} style:padding-bottom={`${win.padBottom}px`} style:grid-template-columns={`repeat(${win.cols}, minmax(0, 1fr))`}>
        {#each shownItems as it, offset (it.key)}
          {@const bd = badges.get(it.key)}
          {@const absIdx = win.first + offset}
          <div class="cell">
            <button type="button" class="sym" class:kb={filter.trim().length > 0 && absIdx === symActive} draggable={draggable} title={`${it.name}${setNames.get(it.key) ? ` · ${setNames.get(it.key)}` : ''}${bd ? ` · ${bd}` : ''}${it.tags.length ? ' · ' + it.tags.join(', ') : ''}`}
                    ondragstart={(e) => dragStart(e, it.key)} onclick={() => { symActive = absIdx; onPick(it.key); }}>
              <img src={thumbs.get(it.key)} alt="" loading="lazy" decoding="async" width="40" height="40" />
              <span class="nm">{it.name}</span>
              {#if bd}<small class="yr">{bd}</small>{:else if !setFilter}<small class="setname">{setNames.get(it.key)}</small>{/if}
            </button>
            <button type="button" class="info" aria-label={`Details and source of ${it.name}`} title="Source, provenance & repair" onclick={() => (infoKey = it.key)}><span>i</span></button>
          </div>
        {/each}
      </div>
    </div>
  </div>
</div>

<style>
  .sb { --paper: #fbf7ec; height: 100%; min-height: 0; display: flex; flex-direction: column; color: var(--text); background: var(--panel); }
  .sb :global(input) { color: var(--text); }
  .ibtn { min-width: 44px; min-height: 44px; padding: 0; border-radius: 12px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 1.05rem; cursor: pointer; flex: none; }
  .infopanel { --paper: #fbf7ec; }
  .picker { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .phead { position: relative; flex: none; display: grid; gap: 5px; padding: 6px 8px; border-bottom: 1px solid var(--line); background: var(--panel); }
  .prow { display: flex; gap: 5px; align-items: center; min-width: 0; }
  .searchbox { flex: 1; min-width: 0; display: flex; align-items: center; gap: 4px; background: var(--bg); border: 1px solid var(--line); border-radius: 9px; padding: 0 7px; min-height: 36px; }
  .searchbox:focus-within { border-color: var(--accent); }
  .searchbox input[type='search'] { flex: 1; min-width: 0; border: 0; background: transparent; padding: 4px 0; min-height: 32px; font-size: 0.9rem; outline: none; }
  .clrbtn { border: 0; background: transparent; color: var(--muted); cursor: pointer; font-size: 0.85rem; padding: 4px; line-height: 1; flex: none; }
  .clrbtn:hover { color: var(--text); }
  .mcount { font-size: 0.72rem; font-weight: 700; color: var(--muted); background: var(--panel-2); border-radius: 999px; padding: 1px 6px; flex: none; white-space: nowrap; }
  .ibtn.compact { min-width: 36px; min-height: 36px; font-size: 0.95rem; }
  .filters { display: flex; align-items: center; gap: 5px; min-width: 0; }
  .setdrop { position: relative; flex: 1 1 0; min-width: 0; }
  .settrigger { width: 100%; display: flex; align-items: center; gap: 5px; min-height: 34px; padding: 0 8px; border-radius: 9px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.84rem; cursor: pointer; text-align: left; }
  .settrigger.open { border-color: var(--accent); }
  .setlbl { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-weight: 600; }
  .setnum { font-size: 0.72rem; font-weight: 700; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 999px; padding: 1px 6px; flex: none; }
  .caret { font-size: 0.72rem; color: var(--muted); flex: none; }
  .setscrim { position: fixed; inset: 0; z-index: 39; background: transparent; border: 0; padding: 0; cursor: default; }
  .setmenu { position: absolute; left: 8px; right: 8px; top: calc(100% - 2px); z-index: 40; min-width: 0; max-height: min(62vh, 420px); display: flex; flex-direction: column;
             background: var(--panel); border: 1px solid var(--line); border-radius: 11px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55); overflow: hidden; }
  .setsearch { flex: none; display: flex; align-items: center; gap: 4px; padding: 5px 7px; border-bottom: 1px solid var(--line); background: var(--bg); }
  .setsearch input { flex: 1; min-width: 0; min-height: 30px; padding: 2px 4px; border: 0; background: transparent; font-size: 0.84rem; outline: none; }
  .setlist { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain; padding: 4px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 2px; align-content: start; }
  .setcat { font-size: 0.68rem; font-weight: 700; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); padding: 6px 6px 2px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .setopt { width: 100%; min-width: 0; display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 5px 7px; min-height: 32px; border: 1px solid transparent; border-radius: 7px; background: transparent; color: var(--text); font: inherit; font-size: 0.8rem; cursor: pointer; text-align: left; box-sizing: border-box; }
  .setopt:hover, .setopt.kb { background: var(--panel-2); border-color: var(--line); }
  .setopt.on { background: var(--accent) !important; color: var(--on-accent) !important; font-weight: 700; }
  .setopt.on .soct { color: var(--on-accent); background: rgba(23, 18, 11, 0.16); border-color: transparent; }
  .sonm { flex: 1 1 0; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .soct { font-size: 0.72rem; font-weight: 700; color: var(--text); background: var(--panel-2); border: 1px solid var(--line); border-radius: 999px; padding: 1px 6px; flex: none; white-space: nowrap; }
  .setfoot { flex: none; display: flex; justify-content: space-between; gap: 6px; padding: 4px 8px; border-top: 1px solid var(--line); background: var(--panel-2); font-size: 0.68rem; color: var(--muted); }
  .fbtn { flex: none; min-height: 34px; padding: 0 9px; border-radius: 9px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.78rem; font-weight: 600; cursor: pointer; white-space: nowrap; }
  .chip { flex: none; min-height: 36px; padding: 0 10px; border-radius: 18px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); cursor: pointer; font: inherit; font-size: 0.8rem;
          max-width: 220px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chip.sm { min-height: 30px; padding: 0 8px; font-size: 0.76rem; }
  .years { display: grid; gap: 5px; padding-top: 3px; border-top: 1px dashed var(--line); }
  .years label { display: flex; align-items: center; gap: 4px; font-size: 0.78rem; color: var(--muted); }
  .yrow { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .years .rng { flex: 1 1 auto; min-width: 0; min-height: 28px; accent-color: var(--accent); }
  .years input[type=number] { width: 76px; min-height: 30px; padding: 3px 6px; font-size: 0.82rem; }
  .ychips { display: flex; flex-wrap: wrap; gap: 4px; }
  .pgrid { flex: 1; min-height: 0; overflow-y: auto; overflow-x: hidden; overscroll-behavior: contain; touch-action: pan-y; padding: 0 6px 6px; }
  .pad { padding: 10px 4px; }
  .vgrid { display: grid; column-gap: 5px; row-gap: 0; box-sizing: border-box; }
  .cell { position: relative; display: grid; height: 68px; margin-top: 6px; }
  .sym { display: grid; grid-template-rows: 40px auto; gap: 1px; justify-items: center; align-content: center; padding: 3px 3px 2px; border-radius: 8px; border: 1px solid var(--line);
         background: var(--paper); color: #1d150b; cursor: pointer; width: 100%; height: 100%; box-sizing: border-box; overflow: hidden; touch-action: pan-y; min-width: 0; }
  .sym:hover, .sym.kb { border-color: var(--accent); box-shadow: 0 0 0 2px rgba(210, 149, 42, 0.35); }
  .sym:active { transform: scale(0.96); }
  .sym img { width: 40px; height: 40px; object-fit: contain; pointer-events: none; }
  .sym .nm { font-size: 0.7rem; font-weight: 600; max-width: 100%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; line-height: 1.15; }
  .sym .yr { position: absolute; left: 3px; top: 3px; font-size: 0.56rem; background: rgba(251, 247, 236, 0.9); color: #5e5140; padding: 0 3px; border-radius: 4px; line-height: 1.25; pointer-events: none; }
  .sym .setname { position: absolute; left: 3px; top: 3px; max-width: calc(100% - 24px); font-size: 0.55rem; background: rgba(251, 247, 236, 0.9); color: #7a6a52; padding: 0 3px; border-radius: 4px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; line-height: 1.25; pointer-events: none; }
  /* Compact corner provenance/repair trigger */
  .info { position: absolute; top: 0; right: 0; width: 24px; height: 24px; padding: 0; border: 0; background: transparent; cursor: pointer; display: grid; place-items: center; touch-action: manipulation; opacity: 0.65; }
  .cell:hover .info, .info:focus-visible { opacity: 1; }
  .info span { width: 16px; height: 16px; border-radius: 50%; background: rgba(94, 81, 64, 0.22); color: #5e5140; font: italic 700 0.7rem/16px Georgia, serif; text-align: center; }
  .muted { color: var(--muted); font-size: 0.82rem; margin: 0; }
  .link { background: none; border: 0; color: var(--focus); cursor: pointer; text-decoration: underline; padding: 0 4px; min-height: 44px; font: inherit; }
  button:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
  .infoscrim { position: fixed; inset: 0; z-index: 60; background: rgba(0, 0, 0, 0.5); }
  .infopanel { position: fixed; z-index: 61; left: 50%; top: 50%; transform: translate(-50%, -50%); width: min(560px, calc(100vw - 24px)); max-height: 80dvh; overflow-y: auto; overscroll-behavior: contain; box-sizing: border-box;
               background: var(--panel); color: var(--text); border: 1px solid var(--line); border-radius: 14px; padding: 12px 14px; box-shadow: 0 10px 40px rgba(0, 0, 0, 0.6); }
  .infopanel.narrow { left: 0; right: 0; top: auto; bottom: 0; transform: none; width: auto; max-height: 78dvh; border-radius: 16px 16px 0 0; padding-bottom: max(14px, env(safe-area-inset-bottom)); }
  .infohead { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 6px; }
  .infohead > div { flex: 1 1 120px; min-width: 0; }
  .infohead img { background: var(--paper); border-radius: 8px; object-fit: contain; }
  .infopanel dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px 12px; margin: 6px 0 0; font-size: 0.88rem; }
  .infopanel dt { color: var(--muted); }
  .infopanel dd { margin: 0; min-width: 0; }
  .infopanel dd.bad { color: #ff9f7a; }
  .infopanel a { color: var(--focus); }
  .flag { display: inline-block; margin: 0 4px 2px 0; padding: 0 8px; border-radius: 10px; border: 1px solid var(--line); font-size: 0.78rem; }
</style>
