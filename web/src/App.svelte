<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Region } from './lib/api';
  import { buildCommands, VIEWS, type Actions, type AppCtx } from './lib/appcommands';
  import { Registry } from './lib/commands';
  import { provideCommands } from './lib/cmdhost';
  import { chatLabel, viewEnabled } from './lib/features';
  import { feat, refreshFeatures } from './lib/featurestore.svelte';
  import { formatHash, type View } from './lib/route';
  import { deviceStore, fit, loadSizes, PANELS, saveSizes } from './lib/panels';
  import { TurnQueue } from './lib/pageturn';
  import { applyTheme, effective, loadTheme, saveTheme, toggled, type ThemePref } from './lib/theme';
  import { install, pwa } from './lib/pwa.svelte';
  import { loadImportJobs, importState } from './lib/importjobs.svelte';
  import { jobFromStatus, type JobStatusDto } from './lib/importer';
  import { saveStamp } from './lib/stamp';
  import { msFont } from './lib/msfont.svelte';
  import { extras } from './lib/extras';
  import { persistViewTools, resetTransforms, setRotation, transformed, viewerRequest, vt } from './lib/viewtools.svelte';
  import { Nav } from './lib/app/nav.svelte';
  import { PageState } from './lib/app/page.svelte';
  import { Notes } from './lib/app/notes.svelte';
  import { Shelf } from './lib/app/shelf.svelte';
  import { TextState } from './lib/app/text.svelte';
  import { Ui } from './lib/app/ui.svelte';
  import { startLive } from './lib/app/live';
  import type { CropBox } from './lib/items';
  import { api } from './lib/api';
  import LibraryNav from './components/LibraryNav.svelte';
  import PwaBar from './components/PwaBar.svelte';
  import TopBar from './components/shell/TopBar.svelte';
  import PageStage from './components/shell/PageStage.svelte';
  import SidePanel from './components/shell/SidePanel.svelte';
  import OtherViews from './components/shell/OtherViews.svelte';
  import CommandPalette from './components/shell/CommandPalette.svelte';
  import Splitter from './components/shell/Splitter.svelte';
  import StatusCard from './components/shell/StatusCard.svelte';
  import EmptyLibrary from './components/shell/EmptyLibrary.svelte';
  import Icon from './components/ui/Icon.svelte';
  import type PageViewer from './components/PageViewer.svelte';

  const nav = new Nav();
  const ui = new Ui();
  const page = new PageState(() => feat.f);
  const notes = new Notes(nav, page, ui);
  const shelf = new Shelf(nav);
  const text = new TextState(nav, page);
  persistViewTools();

  const store = deviceStore();
  let sizes = $state(loadSizes(store));
  const saveSz = () => saveSizes(store, sizes);
  let winW = $state(innerWidth);
  let theme = $state<ThemePref>(loadTheme(store));
  const darkMq = matchMedia('(prefers-color-scheme: dark)');
  let systemDark = $state(darkMq.matches);
  $effect(() => { applyTheme(document.documentElement, theme, systemDark); saveTheme(store, theme); });

  let connected = $state(true);
  let focus = $state<{ region: Region | null; nonce: number } | null>(null);
  let viewer: PageViewer | undefined = $state();
  let labEquation = $state<string | null>(null);
  const turns = new TurnQueue();

  const r = $derived(nav.route);
  const f = $derived(feat.f);
  const chatOn = $derived(ui.chatOpen && f.views.chat);
  const sheetOpen = $derived((r.view === 'page' && (notes.sheetMode !== null || ui.panel === 'findings' || ui.panel === 'items' || (ui.panel === 'counts' && !!page.counts))) || (r.view === 'compare' && ui.panel === 'items'));
  const wide = $derived(winW >= 900);
  const navShown = $derived(wide ? !ui.navHidden : ui.navOpen);
  const shown = $derived(fit(sizes, winW, { nav: wide && navShown, sheet: wide && sheetOpen, chat: wide && chatOn }));
  const pageOpen = $derived(r.view === 'page' && !!page.detail && page.load.s === 'ready');
  const viewInfo = $derived(VIEWS.find((v) => v.view === r.view));
  const pageLabel = $derived(nav.pages[nav.idx]?.label ?? r.p ?? '');
  const title = $derived(r.view === 'page' ? pageLabel || nav.current?.title || 'Manuscript workshop' : r.view === 'filters' ? `${pageLabel} · filter layers` : viewInfo?.label ?? 'Manuscript workshop');
  const sub = $derived(r.view === 'page' && nav.idx >= 0 ? `${nav.idx + 1} of ${nav.pages.length}` : nav.current?.title ?? null);

  const ctx = $derived<AppCtx>({
    view: r.view, m: r.m, features: f, pageOpen,
    canPrev: nav.idx > 0, canNext: nav.pages.length > 0 && nav.idx < nav.pages.length - 1,
    placing: notes.placing, panel: ui.panel, tagsOpen: ui.tagsOpen, textToolsOpen: ui.textToolsOpen, chatOpen: chatOn,
    hasCounts: !!page.counts, findings: page.panelCount, items: shelf.items.length,
    navShown, installable: pwa.installable && !pwa.installed, theme, dark: effective(theme, systemDark) === 'dark',
    hasLines: !!text.layer?.lines.some((l) => l.box),
    tools: { mirror: vt.mirror, flipV: vt.flipV, invert: vt.invert, rotation: vt.rotation, loupe: vt.loupeOn, cone: vt.coneOn, measure: vt.measureOn, lines: vt.linesOpen, symbols: vt.symbolsOpen, aiCrop: vt.aiCropping, itemCrop: ui.itemCropping, transformed: transformed() },
  });

  const m = () => r.m;
  const actions: Actions = {
    turn(delta) { const to = turns.step(nav.idx, delta, nav.pages.length); const mm = m(); if (to !== null && mm) nav.go({ m: mm, p: nav.pages[to].page }); },
    edge(last) { const mm = m(), pg = last ? nav.pages.at(-1) : nav.pages[0]; if (mm && pg) nav.go({ m: mm, p: pg.page }); },
    toggleNav: () => ui.toggleNav(),
    addNote: () => notes.toggleAdd(),
    setPanel(p) { ui.panel = p; if (p) notes.closeSheet(); if (p === 'counts') page.refreshCounts(true); },
    toggleTags: () => (ui.tagsOpen = !ui.tagsOpen),
    toggleTextTools: () => (ui.textToolsOpen = !ui.textToolsOpen),
    toggleChat: () => (ui.chatOpen = !ui.chatOpen),
    openFilters() { const mm = m(); if (mm && r.p) nav.go({ m: mm, p: r.p, view: 'filters', l: null, c: null }); },
    openView(v: View) { const mm = m(); if (mm) nav.go(v === 'page' ? { m: mm, p: r.p ?? nav.pages[0]?.page ?? null } : { m: mm, view: v, t: null }); },
    addManuscript: () => (ui.addOpen = true),
    addText: () => (ui.textsOpen = true),
    removeManuscript: () => (ui.removeOpen = true),
    install: () => install(),
    palette: () => (ui.paletteOpen = true),
    theme: (t) => (theme = t === 'toggle' ? toggled(theme, systemDark) : t),
    viewer: (req) => viewerRequest(req),
    tool(name) {
      if (name === 'angle') vt.angleOpen = !vt.angleOpen;
      else if (name === 'measure') { vt.measureOn = !vt.measureOn; if (vt.measureOn) { ui.itemCropping = false; vt.aiCropping = false; notes.placing = false; } }
      else if (name === 'itemCrop') { ui.itemCropping = !ui.itemCropping; vt.aiCropping = false; vt.measureOn = false; notes.placing = false; }
      else if (name === 'aiCrop') { vt.aiCropping = !vt.aiCropping; ui.itemCropping = false; vt.measureOn = false; notes.placing = false; }
      else { const key = ({ mirror: 'mirror', flipV: 'flipV', invert: 'invert', loupe: 'loupeOn', cone: 'coneOn', measure: 'measureOn', lines: 'linesOpen', symbols: 'symbolsOpen' } as const)[name]; vt[key] = !vt[key]; }
    },
    rotate: (deg) => setRotation(deg === 'flip' ? (Math.abs(vt.rotation) === 180 ? 0 : 180) : deg),
    reset: () => resetTransforms(),
  };
  const registry = new Registry<AppCtx>();
  registry.register(buildCommands(actions));
  $effect(() => { const c = registry.get('view.show.chat'); if (c) registry.register([{ ...c, label: chatLabel(f) }]); });
  provideCommands({ registry, ctx: () => ctx, run: (id) => registry.run(id, ctx), mac: /Mac|iPhone|iPad/.test(navigator.platform) });

  // Per route: the page loads (or the stage is cleared); per manuscript: its lists and settings.
  $effect(() => {
    const { m: mm, p, view } = nav.route;
    notes.resetForPage(); shelf.selectedKey = null; ui.itemCropping = false; text.highlight = null; page.countsError = null;
    if (nav.idx >= 0) turns.arrived(nav.idx);
    if (!feat.loaded) return;   // the features answer says which routes exist (one round trip at start)
    // Opening or clearing the page reads and writes its load state: untracked, so this effect
    // depends on the route only (a page route without a page used to loop here, see `close`).
    untrack(() => { if (mm && p && view === 'page') page.open(mm, p); else if (view === 'page') page.close(); });
  });
  $effect(() => {
    const mm = nav.route.m;
    if (!mm) return;
    nav.loadPages(mm); nav.remember(); shelf.ensure(mm); notes.loadPalette(mm); notes.loadRecent(mm); text.loadSummary(mm); text.loadVariants(mm);
  });
  $effect(() => { if (nav.route.m && nav.route.view === 'findings') page.refreshAllFindings(nav.route.m); });
  $effect(() => { text.persist(); });
  $effect(() => { saveStamp(notes.stamp); });
  $effect(() => { if (notes.stamp && nav.route.view === 'page') notes.placing = true; });
  $effect(() => { text.saveChoice(); });
  $effect(() => { text.loadFace(); });
  // Views that draw glyphs without being handed the font use the same one (not an alphabet's).
  $effect(() => { msFont.family = text.alphaLayer ? null : text.family; msFont.cov = text.alphaLayer ? null : text.cov; msFont.label = text.fontLabel; msFont.options = text.options; msFont.choice = text.choice; });
  msFont.setChoice = (id: string) => { text.choice = id; };

  function goToItemPage(p: string, box?: CropBox | null) {
    if (!r.m) return;
    nav.go({ m: r.m, p });
    if (box) focus = { region: { image: '', shape: { type: 'rect', x: box.x, y: box.y, w: Math.max(1e-4, box.w), h: Math.max(1e-4, box.h) } }, nonce: Date.now() };
  }
  function openBox(p: string, b: [number, number, number, number]) { goToItemPage(p, { x: b[0], y: b[1], w: b[2] - b[0], h: b[3] - b[1] } as CropBox); }
  function cropDone(box: { x: number; y: number; w: number; h: number } | null) {
    ui.cropping = false;
    if (!box || !r.m || !r.p) return;
    if (!extras.pageCrop) return;
    try { sessionStorage.setItem('ws-lab-crop', JSON.stringify({ m: r.m, page: r.p, ...box })); } catch { /* no storage */ }
    nav.go({ m: r.m, view: extras.pageCrop.view, t: null });
  }
  function importStarted(jobs: JobStatusDto[]) {
    for (const j of jobs) importState.jobs = { ...importState.jobs, [j.id]: jobFromStatus(j) };
    ui.addOpen = false; if (!wide) ui.navOpen = true;
    nav.loadManuscripts();
  }
  function removed(slug: string) { ui.removeOpen = false; nav.loadManuscripts().then(() => { if (r.m === slug) nav.go({ m: nav.manuscripts[0]?.slug ?? null, p: null }); }); }
  function popOut() { if (window.open(`${location.pathname}#/chat`, 'workshop-chat', 'popup,width=480,height=820')) ui.chatOpen = false; }

  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || ui.paletteOpen) return;
    if (e.key === 'Escape') { ui.navOpen = false; notes.placing = false; notes.popupId = null; shelf.selectedKey = null; notes.stamp = null; notes.prefill = null; ui.cropping = false; ui.itemCropping = false; vt.aiCropping = false; vt.measureOn = false; vt.coneOn = false; return; }
    const t = e.target as HTMLElement | null;
    // Arrow keys belong to whatever widget has them (sliders, splitters, menus, dialogs, tabs).
    if (e.key.startsWith('Arrow') && t?.closest?.('[role="slider"],[role="separator"],[role="menu"],[role="listbox"],[role="tablist"],[role="radiogroup"],[role="dialog"],[aria-modal="true"],input,select,textarea')) return;
    if ((e.key === 'f' || e.key === 'F') && r.view === 'filters' && !e.ctrlKey && !e.metaKey && r.m && r.p && !t?.closest?.('input,textarea,select')) { nav.go({ m: r.m, p: r.p }); e.preventDefault(); return; }
    const c = registry.forKey(e, ctx);
    if (c) { e.preventDefault(); e.stopPropagation(); c.run(ctx); }
  }

  onMount(() => {
    addEventListener('hashchange', nav.onHash);
    const onResize = () => (winW = innerWidth);
    addEventListener('resize', onResize);
    const onScheme = (e: MediaQueryListEvent) => (systemDark = e.matches);
    darkMq.addEventListener('change', onScheme);
    const online = () => { page.setOnline(true); nav.loadManuscripts(); if (r.m) nav.loadPages(r.m, true); refreshFeatures(); };
    const offline = () => page.setOnline(false);
    addEventListener('online', online); addEventListener('offline', offline);
    api.me().then((x) => (notes.me = x.author), () => {});
    nav.loadManuscripts();
    refreshFeatures().then((ff) => {
      extras.start(ff);
      if (ff.views.import) loadImportJobs();
    });
    const s = startLive({ nav, page, shelf, onFocus: (x) => (focus = x), onStatus: (c) => (connected = c) });
    return () => { removeEventListener('hashchange', nav.onHash); removeEventListener('resize', onResize); darkMq.removeEventListener('change', onScheme); removeEventListener('online', online); removeEventListener('offline', offline); s.close(); };
  });
  const tools = $derived(VIEWS.filter((v) => r.m && viewEnabled(f, v.view)).map((v) => ({ id: v.view, label: v.label, href: formatHash({ m: r.m, view: v.view }), current: r.view === v.view })));
</script>

<svelte:window onkeydown={onKey} />

{#if r.view === 'chat'}
  <div class="popout">{#await import('./components/ChatPanel.svelte') then { default: ChatPanel }}<ChatPanel popout={true} />{/await}</div>
{:else}
<a class="skip" href="#ws-main" onclick={(e) => { e.preventDefault(); document.getElementById('ws-main')?.focus(); }}>Skip to the page</a>
<div class="app" class:wide style:--navw={`${shown.nav}px`} style:--sheetw={`${shown.sheet}px`} style:--chatw={`${shown.chat}px`}>
  <TopBar {ctx} {title} {sub} {connected} />
  {#if !page.online}<p class="offline" role="status"><Icon name="wifi-slash" size={16} /> Offline. Pages opened before still work; changes need the connection.</p>{/if}
  <div class="body">
    <main id="ws-main" class="stage" tabindex="-1" aria-label={title}>
      {#if nav.error && !nav.manuscripts.length}
        <StatusCard icon="wifi-slash" title="The library could not be loaded" body={nav.error} action="Try again" onAction={() => nav.loadManuscripts()} />
      {:else if nav.libraryLoaded && !nav.manuscripts.length}
        <EmptyLibrary canAdd={f.views.import} onAdd={() => (ui.addOpen = true)} />
      {:else if !viewEnabled(f, r.view) && feat.loaded}
        <StatusCard icon="squares-four" title="This view is not turned on here" body="The server's configuration does not include it." action="Back to the page" onAction={() => actions.openView('page')} />
      {:else if r.view === 'page'}
        {#if r.m}<PageStage {ctx} {nav} {page} {notes} {shelf} {text} {ui} bind:textShare={sizes.text} onSizes={saveSz} {focus} bind:viewer onCropDone={cropDone}
                   onOpenChat={() => (ui.chatOpen = true)} onGoItemPage={goToItemPage} />{/if}
      {:else if r.m}
        <OtherViews {nav} {page} {shelf} onGoItemPage={goToItemPage} onOpenBox={openBox}
                    onAskChat={(k) => { if (r.m) { nav.go({ m: r.m, view: 'lab', t: k }); ui.chatOpen = true; } }}
                    onAskEquation={(k) => { if (r.m && k) { labEquation = `${r.m}/${k}`; ui.chatOpen = true; } }} />
      {/if}
    </main>
    <aside class="nav" class:open={ui.navOpen} class:hidden={wide && ui.navHidden} aria-label="Library panel">
      <LibraryNav manuscripts={nav.manuscripts} pages={nav.pages} m={r.m} p={r.p} canImport={f.views.import} {tools}
                  onPick={(mm, p) => nav.go({ m: mm, p })} onClose={() => (ui.navOpen = false)}
                  onAdd={() => (ui.addOpen = true)} onTexts={() => (ui.textsOpen = true)} onRemove={() => (ui.removeOpen = true)} />
    </aside>
    {#if wide && navShown}<div class="sp sp-nav"><Splitter spec={PANELS.nav} bind:value={sizes.nav} dir={1} label="Resize the library" onDone={saveSz} /></div>{/if}
    {#if sheetOpen}
      {#if wide}<div class="sp sp-sheet"><Splitter spec={PANELS.sheet} bind:value={sizes.sheet} dir={-1} label="Resize the side panel" onDone={saveSz} /></div>{/if}
      <aside class="sheet" aria-label="Side panel"><SidePanel {nav} {page} {notes} {shelf} {ui} onGoItemPage={goToItemPage} /></aside>
    {/if}
    {#if chatOn}
      {#if wide}<div class="sp sp-chat"><Splitter spec={PANELS.chat} bind:value={sizes.chat} dir={-1} label="Resize the assistant" onDone={saveSz} /></div>{/if}
      <aside class="chat" aria-label={chatLabel(f)}>
        {#await import('./components/ChatPanel.svelte') then { default: ChatPanel }}
          <ChatPanel pageId={page.detail && r.view === 'page' ? `${page.detail.manuscript}/${page.detail.page}` : null} composition={r.view === 'lab' && r.m && r.t ? `${r.m}/${r.t}` : null}
                     equation={r.view === 'lab' ? labEquation : null} onClose={() => (ui.chatOpen = false)} onPopOut={popOut} />
        {/await}
      </aside>
    {/if}
  </div>
  {#if ui.navOpen && !wide}<button type="button" class="scrim" aria-label="Close library" onclick={() => (ui.navOpen = false)}></button>{/if}
</div>
{#if ui.addOpen}{#await import('./components/AddDialog.svelte') then { default: AddDialog }}<AddDialog onClose={() => (ui.addOpen = false)} onStarted={importStarted} onOpenExisting={(slug) => { ui.addOpen = false; nav.go({ m: slug, p: null }); }} />{/await}{/if}
{#if ui.textsOpen && r.m}{#await import('./components/TextsDialog.svelte') then { default: TextsDialog }}<TextsDialog m={r.m} title={nav.current?.title ?? r.m} onClose={() => (ui.textsOpen = false)} onDone={() => page.refreshRecords()} />{/await}{/if}
{#if ui.removeOpen && r.m}{#await import('./components/RemoveDialog.svelte') then { default: RemoveDialog }}<RemoveDialog m={r.m} onClose={() => (ui.removeOpen = false)} onRemoved={removed} />{/await}{/if}
<CommandPalette bind:open={ui.paletteOpen} {ctx} />
<PwaBar />
{/if}
{#each extras.overlays as o (o.when)}{#if f.views[o.when]}{#await o.load() then { default: Layer }}<Layer m={r.m} />{/await}{/if}{/each}
{#if extras.repair?.active()}{#await extras.repair.modal() then { default: RepairModal }}<RepairModal />{/await}{/if}

<style>
  .app { height: 100vh; height: 100dvh; display: flex; flex-direction: column; overflow: hidden; background: var(--ws-color-canvas); }
  :global(html.vv) .app, :global(html.vv) .popout { height: var(--app-h); }
  .popout { height: 100dvh; }
  .skip { position: fixed; z-index: 100; left: var(--ws-space-2); top: -100px; padding: var(--ws-space-2) var(--ws-space-3); border-radius: var(--ws-radius-md); background: var(--ws-color-accent); color: var(--ws-color-on-accent); font-weight: 600; text-decoration: none; }
  .skip:focus { top: var(--ws-space-2); }
  .offline { display: flex; align-items: center; gap: var(--ws-space-2); margin: 0; padding: var(--ws-space-1) var(--ws-space-3); background: var(--ws-color-sunken); color: var(--ws-color-warning); border-bottom: 1px solid var(--ws-color-border); font-size: var(--ws-type-label-size); }
  .body { flex: 1; min-height: 0; display: flex; position: relative; }
  .stage { position: relative; flex: 1; min-width: 0; min-height: 0; overflow: hidden; order: 2; background: var(--ws-color-sunken); }
  .stage:focus-visible { outline-offset: -2px; }
  /* Phones: one column; the library is a drawer, panels are bottom sheets, the assistant is full screen. */
  .nav { position: fixed; z-index: 40; top: 0; bottom: 0; left: 0; width: min(86vw, 340px); transform: translateX(-102%); transition: transform var(--ws-motion-normal) var(--ws-easing-standard); box-shadow: var(--ws-elevation-3); visibility: hidden; }
  .nav.open { transform: none; visibility: visible; }
  .scrim { position: fixed; inset: 0; z-index: 35; border: 0; background: color-mix(in srgb, var(--ws-color-shadow) 50%, transparent); }
  .sheet { position: fixed; z-index: 30; left: 0; right: 0; bottom: 0; height: 62dvh; border-top: 1px solid var(--ws-color-border); border-radius: var(--ws-radius-xl) var(--ws-radius-xl) 0 0; overflow: hidden; box-shadow: var(--ws-elevation-3); padding-bottom: env(safe-area-inset-bottom); background: var(--ws-color-surface); }
  .chat { position: fixed; z-index: 50; inset: 0; background: var(--ws-color-surface); }
  .sp { display: flex; }
  /* Computers: library | page | side panel | assistant, every divider draggable. */
  .wide .nav { position: static; order: 0; transform: none; visibility: visible; width: var(--navw); flex: none; box-shadow: none; border-right: 1px solid var(--ws-color-border); min-height: 0; }
  .wide .nav.hidden { display: none; }
  .wide .sp-nav { order: 1; } .wide .sp-sheet { order: 3; } .wide .sp-chat { order: 5; }
  .wide .sheet { position: static; order: 4; width: var(--sheetw); flex: none; height: auto; border: 0; border-left: 1px solid var(--ws-color-border); border-radius: 0; box-shadow: none; padding: 0; min-height: 0; }
  .wide .chat { position: static; order: 6; width: var(--chatw); flex: none; border-left: 1px solid var(--ws-color-border); min-height: 0; }
</style>
